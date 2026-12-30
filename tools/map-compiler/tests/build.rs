use anyhow::Result;
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn build(output: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_map-compiler"));
    command
        .args([
            "build",
            "--input",
            "tests/basemap.osm.pbf",
            "--inland",
            "--output",
        ])
        .arg(output);
    command
}

fn validate(dir: &Path, error: Option<&str>) -> Result<()> {
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["validate", "--region"])
        .arg(dir)
        .output()?;
    let stderr = String::from_utf8_lossy(&result.stderr);
    if let Some(message) = error {
        assert_eq!(result.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains(message), "{stderr}");
    } else {
        assert!(result.status.success(), "{stderr}");
    }
    Ok(())
}

#[test]
fn failed_build_leaves_no_region_or_work_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("region");
    let result = build(&output)
        .arg("--tilemaker")
        .arg(dir.path().join("missing-tilemaker"))
        .output()?;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("missing-tilemaker"));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

#[test]
fn cache_cannot_create_output_before_publication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("region");
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args([
            "build",
            "--input",
            "tests/basemap.osm.pbf",
            "--offline",
            "--output",
        ])
        .arg(&output)
        .arg("--cache-dir")
        .arg(output.join("cache"))
        .output()?;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("outside"));
    assert!(!output.exists());
    Ok(())
}

#[cfg(unix)]
fn build_with_way(dir: &Path, way: u64) -> Result<std::process::Output> {
    use fast_mvt::{MvtGeometry, MvtLayerBuilder};
    use pmtiles::{PmTilesWriter, TileCoord, TileType};
    use std::os::unix::fs::PermissionsExt;
    let base = dir.join("other.pmtiles");
    let mut feature =
        MvtLayerBuilder::new("buildings")?.feature(&MvtGeometry::Point((0, 0).into()))?;
    feature.id(Some(way));
    feature.tag("osm_type", "way")?;
    let mut archive = PmTilesWriter::new(TileType::Mvt)
        .min_zoom(14)
        .max_zoom(14)
        .metadata(r#"{"vector_layers":[{"id":"buildings","fields":{"osm_type":"String"}}]}"#)
        .create(fs::File::create(&base)?)?;
    archive.add_tile(TileCoord::new(14, 8192, 8192)?, &feature.end().encode())?;
    archive.finalize()?;
    let program = dir.join("tilemaker");
    fs::write(
        &program,
        "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift || exit 1; done\ncp \"$BASE\" \"$2\"\n",
    )?;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
    Ok(build(&dir.join("region"))
        .arg("--tilemaker")
        .arg(&program)
        .env("BASE", base)
        .output()?)
}

#[test]
#[cfg(unix)]
fn inconsistent_basemap_fails_after_generation_without_publishing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("region");
    let result = build_with_way(dir.path(), 999)?;
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("unknown way/999"), "{stderr}");
    assert!(!output.exists());
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
#[cfg(unix)]
fn region_must_be_self_contained() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let result = build_with_way(dir.path(), 10_000_000_003)?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let region = dir.path().join("region");
    validate(&region, None)?;
    let base = region.join("basemap.pmtiles");
    fs::remove_file(&base)?;
    std::os::unix::fs::symlink(dir.path().join("other.pmtiles"), base)?;
    validate(&region, Some("regular file"))
}

#[test]
fn refuses_even_an_empty_existing_destination() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let result = build(dir.path())
        .args(["--tilemaker", "missing-tilemaker"])
        .output()?;
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("already exists"));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

#[test]
fn validate_requires_either_a_region_or_three_paths() -> Result<()> {
    for args in [
        &["--region", "map", "--features", "features.sqlite"][..],
        &["--basemap", "base.pmtiles"],
        &[],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
            .arg("validate")
            .args(args)
            .output()?;
        assert_eq!(result.status.code(), Some(2));
    }
    Ok(())
}

#[test]
#[ignore = "requires Tilemaker; set TILEMAKER or install it on PATH"]
fn published_region_is_portable_and_detects_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("region");
    let result = build(&output)
        .args(["--max-zoom", "16", "--tilemaker"])
        .arg(std::env::var_os("TILEMAKER").unwrap_or_else(|| "tilemaker".into()))
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let moved = dir.path().join("moved region");
    fs::rename(output, &moved)?;
    assert_eq!(fs::read_dir(&moved)?.count(), 4);
    validate(&moved, None)?;
    let path = moved.join("manifest.json");
    let original = fs::read(&path)?;
    let mut manifest: Value = serde_json::from_slice(&original)?;
    assert_eq!(manifest["region_id"], "basemap");
    assert_eq!(manifest["format_version"], 1);
    assert_eq!(
        manifest["bounds"],
        serde_json::json!([30.318, 59.928, 30.324, 59.932])
    );
    assert_eq!(
        pmtiles::PmTilesReader::new_with_path(moved.join("places.pmtiles"))?
            .get_header()
            .max_zoom,
        16
    );
    manifest["build_id"] = "different".into();
    fs::write(&path, serde_json::to_vec(&manifest)?)?;
    validate(&moved, Some("build_id"))?;
    fs::write(path, original)?;
    let base = moved.join("basemap.pmtiles");
    let mut bytes = fs::read(&base)?;
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(base, bytes)?;
    validate(&moved, Some("basemap.pmtiles"))?;
    Ok(())
}
