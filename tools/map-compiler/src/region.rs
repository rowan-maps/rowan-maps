use crate::{BaseOptions, Files, places, sqlite, validate};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io,
    path::Path,
};

const BASEMAP: &str = "basemap.pmtiles";
const PLACES: &str = "places.pmtiles";
const FEATURES: &str = "features.sqlite";
const MANIFEST: &str = "manifest.json";
const FORMAT_VERSION: u32 = 1;
const ARTIFACTS: [&str; 3] = [BASEMAP, PLACES, FEATURES];

pub fn build(files: &Files, base: &BaseOptions, max_zoom: u8, region: &str) -> Result<()> {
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
    validate_files(&staged)?;
    let mut manifest = metadata(&staged)?;
    manifest["files"] = fingerprints(&staged)?;
    fs::write(staged.join(MANIFEST), serde_json::to_vec_pretty(&manifest)?)?;
    for name in [BASEMAP, PLACES, FEATURES, MANIFEST] {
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

fn validate_files(dir: &Path) -> Result<()> {
    validate::region(&dir.join(BASEMAP), &dir.join(PLACES), &dir.join(FEATURES))
}

fn fingerprint(path: &Path) -> Result<Value> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let size = io::copy(&mut file, &mut hash)?;
    Ok(json!({"size_bytes":size,"sha256":format!("{:x}",hash.finalize())}))
}

fn fingerprints(dir: &Path) -> Result<Value> {
    let mut files = json!({});
    for name in ARTIFACTS {
        files[name] = fingerprint(&dir.join(name)).with_context(|| format!("reading {name}"))?;
    }
    Ok(files)
}

fn metadata(dir: &Path) -> Result<Value> {
    let db = Connection::open_with_flags(dir.join(FEATURES), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let (region, build) = places::catalog_ids(&db)?;
    let compiler: String = db.query_row(
        "SELECT value FROM metadata WHERE key='compiler_version'",
        [],
        |row| row.get(0),
    )?;
    let timestamp: Option<i64> = db
        .query_row(
            "SELECT value FROM metadata WHERE key='osm_timestamp'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let archive = pmtiles::PmTilesReader::new_with_path(dir.join(BASEMAP))?;
    let h = archive.get_header();
    let mut result = json!({
        "format_version":FORMAT_VERSION,
        "region_id":region,
        "build_id":build,
        "compiler_version":compiler,
        "bounds":[h.min_longitude,h.min_latitude,h.max_longitude,h.max_latitude],
    });
    if let Some(timestamp) = timestamp {
        result["osm_timestamp"] = json!(timestamp);
    }
    Ok(result)
}

pub fn check(dir: &Path) -> Result<()> {
    for name in ARTIFACTS.into_iter().chain([MANIFEST]) {
        let path = dir.join(name);
        let info = path
            .symlink_metadata()
            .with_context(|| format!("reading {}", path.display()))?;
        ensure!(info.is_file(), "{name} must be a regular file");
    }
    let path = dir.join(MANIFEST);
    let declared: Value = serde_json::from_slice(
        &fs::read(&path).with_context(|| format!("reading {}", path.display()))?,
    )
    .context("invalid manifest.json")?;
    ensure!(
        declared["format_version"] == FORMAT_VERSION,
        "unsupported manifest format_version"
    );
    let files = fingerprints(dir)?;
    for name in ARTIFACTS {
        ensure!(
            declared["files"][name] == files[name],
            "size or SHA-256 mismatch for {name}"
        );
    }
    ensure!(declared["files"] == files, "unexpected file in manifest");
    let actual = metadata(dir)?;
    for key in [
        "region_id",
        "build_id",
        "bounds",
        "compiler_version",
        "osm_timestamp",
    ] {
        ensure!(
            declared.get(key) == actual.get(key),
            "manifest {key} mismatch"
        );
    }
    validate_files(dir)
}
