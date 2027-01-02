use crate::{BaseOptions, Files, places, routing, sqlite, validate};
use anyhow::{Context, Result, ensure};
use rowan_region::{
    Region,
    format::{
        ARTIFACTS, Artifact, BASEMAP, FEATURES, FORMAT_VERSION, MANIFEST, Manifest, PLACES,
        ROUTING, catalog_ids, catalog_versions,
    },
};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io,
    path::Path,
};

pub fn build(
    files: &Files,
    base: &BaseOptions,
    valhalla: &Path,
    max_zoom: u8,
    region: &str,
) -> Result<()> {
    let output = &files.output;
    ensure!(
        !output.try_exists()? && !output.is_symlink(),
        "{} already exists",
        output.display()
    );
    let work = tempfile::tempdir_in(output.parent().context("missing output parent")?)?;
    // Keep Tilemaker's profile, mask and other work files outside the package.
    let staged = work.path().join("region");
    fs::create_dir(&staged)?;
    let basemap = work.path().join(BASEMAP);
    base.write(files, &basemap)?;
    fs::rename(basemap, staged.join(BASEMAP))?;
    let features = staged.join(FEATURES);
    sqlite::write(&files.input, &features, region)?;
    places::write(&features, &staged.join(PLACES), max_zoom)?;
    routing::build(
        &files.input,
        valhalla,
        &base.cache.directory(output),
        &staged.join(ROUTING),
    )?;
    let manifest = manifest(&staged)?;
    validate_files(&staged, &manifest)?;
    fs::write(staged.join(MANIFEST), serde_json::to_vec_pretty(&manifest)?)?;
    for name in ARTIFACTS.into_iter().chain([MANIFEST]) {
        File::options()
            .write(true)
            .open(staged.join(name))?
            .sync_all()?;
    }
    publish(&staged, output).with_context(|| format!("publishing {}", output.display()))?;
    println!("Built {}", output.display());
    Ok(())
}

fn publish(staged: &Path, output: &Path) -> Result<()> {
    #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, staged, CWD, output, RenameFlags::NOREPLACE)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        // Windows cannot replace a directory with MoveFileEx.
        fs::rename(staged, output)?;
        Ok(())
    }
    #[cfg(not(any(
        windows,
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android"
    )))]
    anyhow::bail!(
        "atomic no-replace directory rename is unavailable for {} -> {}",
        staged.display(),
        output.display()
    )
}

fn validate_files(dir: &Path, manifest: &Manifest) -> Result<()> {
    let ways = if manifest.files.contains_key(ROUTING) {
        routing::validate(&dir.join(ROUTING), manifest.bounds)?
    } else {
        routing::Ways::new()
    };
    validate::region(
        &dir.join(BASEMAP),
        &dir.join(PLACES),
        &dir.join(FEATURES),
        ways,
    )
}

fn fingerprint(path: &Path) -> Result<Artifact> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let size = io::copy(&mut file, &mut hash)?;
    Ok(Artifact {
        size_bytes: size,
        sha256: format!("{:x}", hash.finalize()),
    })
}

fn manifest(dir: &Path) -> Result<Manifest> {
    let db = Connection::open_with_flags(dir.join(FEATURES), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let (region_id, build_id) = catalog_ids(&db)?;
    let (compiler_version, osm_timestamp) = catalog_versions(&db)?;
    let archive = pmtiles::PmTilesReader::new_with_path(dir.join(BASEMAP))?;
    let h = archive.get_header();
    let mut files = std::collections::BTreeMap::new();
    for name in ARTIFACTS {
        files.insert(
            name.to_owned(),
            fingerprint(&dir.join(name)).with_context(|| format!("reading {name}"))?,
        );
    }
    Ok(Manifest {
        format_version: FORMAT_VERSION,
        region_id,
        build_id,
        compiler_version,
        osm_timestamp,
        bounds: [
            h.min_longitude,
            h.min_latitude,
            h.max_longitude,
            h.max_latitude,
        ],
        files,
    })
}

pub fn check(dir: &Path) -> Result<()> {
    let region = Region::open(dir)?;
    for (name, expected) in &region.manifest().files {
        ensure!(
            *expected == fingerprint(&dir.join(name))?,
            "size or SHA-256 mismatch for {name}"
        );
    }
    validate_files(dir, region.manifest())
}
