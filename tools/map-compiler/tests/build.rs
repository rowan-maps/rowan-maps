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
    let line = MvtGeometry::LineString(vec![(0, 0), (100, 100)].into());
    let mut feature = MvtLayerBuilder::new("streets")?.feature(&line)?;
    feature.tag("kind", "primary")?;
    feature.id(Some(way));
    feature.tag("osm_type", "way")?;
    let mut archive = PmTilesWriter::new(TileType::Mvt)
        .min_zoom(14)
        .max_zoom(14)
        .metadata(r#"{"vector_layers":[{"id":"streets","fields":{"osm_type":"String","kind":"String"}}]}"#)
        .create(fs::File::create(&base)?)?;
    archive.add_tile(TileCoord::new(14, 8192, 8192)?, &feature.end().encode())?;
    archive.finalize()?;
    let program = dir.join("tilemaker");
    fs::write(
        &program,
        "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift || exit 1; done\ncp \"$BASE\" \"$2\"\n",
    )?;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
    // Real Valhalla 3.9.3 output from basemap.osm.pbf. Keep the ordinary
    // package tests independent of the host tools and their spatial databases.
    let tools = tempfile::tempdir()?;
    let builder = tools.path().join("valhalla_build_tiles");
    fs::write(
        &builder,
        r#"#!/bin/sh
set -eu
mkdir -p tiles/0/003 tiles/2/000/863
cp "$FIXTURES/level0.gph" tiles/0/003/382.gph
cp "$FIXTURES/level2.gph" tiles/2/000/863/401.gph
"#,
    )?;
    fs::set_permissions(&builder, fs::Permissions::from_mode(0o700))?;
    for db in ["admin.sqlite", "tz.sqlite"] {
        fs::File::create(tools.path().join(db))?;
    }
    Ok(build(&dir.join("region"))
        .arg("--tilemaker")
        .arg(&program)
        .arg("--valhalla")
        .arg(builder)
        .arg("--cache-dir")
        .arg(tools.path())
        .env("FIXTURES", Path::new("tests").canonicalize()?)
        .env("BASE", base)
        .output()?)
}

#[test]
#[cfg(unix)]
fn missing_routing_way_prevents_publication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let result = build_with_way(dir.path(), 10_000_000_003)?;
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("way/10000000001"), "{stderr}");
    assert!(!dir.path().join("region").exists());
    Ok(())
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
fn mobile_bindings_preserve_ids_tags_and_optional_places() -> Result<()> {
    use rowan_ffi::{ElementType, Geometry, NativeRegion, RegionError};
    let dir = tempfile::tempdir()?;
    let result = build_with_way(dir.path(), 10_000_000_001)?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let path = dir.path().join("region").to_string_lossy().into_owned();
    let region = NativeRegion::open(path)?;
    assert_eq!(region.info().region_id, "basemap");
    assert!(region.info().has_routing);
    assert!(matches!(region.lookup(7), Err(RegionError::InvalidId)));
    assert!(region.lookup(4000)?.is_none());
    let road = region.lookup(40_000_000_005)?.unwrap();
    assert_eq!(road.osm_id, 10_000_000_001);
    assert_eq!(road.osm_type, ElementType::Way);
    assert_eq!(road.geometry_type, Geometry::Line);
    assert_eq!(road.tags["name:zh-Hant"], "測試");
    assert!(road.place.is_none());
    let cafe = region.lookup(40_000_000_013)?.unwrap();
    assert!(cafe.categories.contains(&"building".into()));
    assert_eq!(cafe.place.unwrap().categories, ["cafe"]);
    assert!(cafe.position.is_none());
    let node = region.lookup(20)?.unwrap();
    assert_eq!(node.position.unwrap().lon_e7, 303_200_000);
    Ok(())
}

#[test]
#[cfg(unix)]
fn reader_opens_compiler_output_and_rejects_mixed_builds() -> Result<()> {
    use rowan_features::{Category, FeatureId, GeometryType};
    use rowan_region::Region;
    let dir = tempfile::tempdir()?;
    let result = build_with_way(dir.path(), 10_000_000_001)?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let path = dir.path().join("region");
    let mut region = Region::open(&path)?;
    assert_eq!(region.manifest().region_id, "basemap");
    let center = rowan_features::Position {
        lon_e7: 303_200_000,
        lat_e7: 599_300_000,
    };
    let hits = region.search("COF", center, 5)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].feature_id.raw(), 20);
    assert_eq!(hits[0].name.as_deref(), Some("Coffee"));
    assert_eq!(hits[0].category, Category::Cafe);
    assert_eq!(hits[0].position, center);
    assert_eq!(hits[0].distance_m, 0);
    let road = region
        .lookup(FeatureId::from_raw(40_000_000_005).unwrap())?
        .unwrap();
    assert_eq!(road.feature.geometry_type, GeometryType::Line);
    assert_eq!(road.feature.tags["name:zh-Hant"], "測試");
    assert_eq!(road.feature.osm_version, Some(1));
    assert!(road.categories.contains(&Category::Road));
    assert!(road.place.is_none());
    let cafe = region
        .lookup(FeatureId::from_raw(40_000_000_013).unwrap())?
        .unwrap();
    assert_eq!(cafe.feature.geometry_type, GeometryType::Area);
    assert!(cafe.categories.contains(&Category::Building));
    assert_eq!(cafe.place.unwrap().categories, [Category::Cafe]);
    assert!(region.lookup(FeatureId::from_raw(4000).unwrap())?.is_none());
    drop(region);
    let wal = path.join("features.sqlite-wal");
    fs::write(&wal, b"not part of the installed package")?;
    assert!(Region::open(&path).is_err());
    fs::remove_file(wal)?;
    let file = path.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&file)?)?;
    manifest["build_id"] = "different".into();
    fs::write(&file, serde_json::to_vec(&manifest)?)?;
    assert!(Region::open(&path).is_err());
    Ok(())
}

#[test]
#[cfg(unix)]
fn legacy_region_gets_the_same_search_without_rewriting_the_catalog() -> Result<()> {
    use rowan_features::Position;
    use rowan_region::Region;
    use sha2::{Digest, Sha256};

    let dir = tempfile::tempdir()?;
    let result = build_with_way(dir.path(), 10_000_000_001)?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let path = dir.path().join("region");
    let catalog = path.join("features.sqlite");
    rusqlite::Connection::open(&catalog)?.execute_batch("DROP TABLE search_fts; VACUUM")?;
    let before = fs::read(&catalog)?;
    let file = path.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&file)?)?;
    manifest["format_version"] = 1.into();
    manifest["files"]
        .as_object_mut()
        .unwrap()
        .remove("routing.tar");
    fs::remove_file(path.join("routing.tar"))?;
    manifest["files"]["features.sqlite"] = serde_json::json!({
        "size_bytes": before.len(), "sha256":format!("{:x}",Sha256::digest(&before))
    });
    fs::write(file, serde_json::to_vec(&manifest)?)?;
    validate(&path, None)?;
    let mobile = rowan_ffi::NativeRegion::open(path.to_string_lossy().into_owned())?;
    assert!(!mobile.info().has_routing);
    let center = Position {
        lon_e7: 303_200_000,
        lat_e7: 599_300_000,
    };
    let mut region = Region::open(&path)?;
    for q in ["co", "coffee", "cofefe", "сщаауу"] {
        assert_eq!(region.search(q, center, 1)?[0].feature_id.raw(), 20);
    }
    assert_eq!(fs::read(&catalog)?, before);
    Ok(())
}

#[test]
#[cfg(unix)]
fn region_must_be_self_contained() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let result = build_with_way(dir.path(), 10_000_000_001)?;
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
#[ignore = "requires Tilemaker, Valhalla 3.9.3 and VALHALLA_CACHE"]
fn published_region_is_portable_and_detects_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("region");
    let result = build(&output)
        .args(["--max-zoom", "16", "--tilemaker"])
        .arg(std::env::var_os("TILEMAKER").unwrap_or_else(|| "tilemaker".into()))
        .arg("--valhalla")
        .arg(
            std::env::var_os("VALHALLA_BUILD_TILES")
                .unwrap_or_else(|| "valhalla_build_tiles".into()),
        )
        .arg("--cache-dir")
        .arg(std::env::var_os("VALHALLA_CACHE").unwrap_or_else(|| ".rowan-cache".into()))
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let moved = dir.path().join("moved region");
    fs::rename(output, &moved)?;
    assert_eq!(fs::read_dir(&moved)?.count(), 5);
    validate(&moved, None)?;
    let path = moved.join("manifest.json");
    let original = fs::read(&path)?;
    let mut manifest: Value = serde_json::from_slice(&original)?;
    assert_eq!(manifest["region_id"], "basemap");
    assert_eq!(manifest["format_version"], 2);
    let graph = moved.join("routing.tar");
    let bytes = fs::read(&graph)?;
    assert!(bytes.starts_with(b"index.bin\0"));
    fs::remove_file(&graph)?;
    validate(&moved, Some("routing.tar"))?;
    let mut broken = bytes.clone();
    broken[512] ^= 1;
    fs::write(&graph, &broken)?;
    validate(&moved, Some("SHA-256 mismatch for routing.tar"))?;
    use sha2::{Digest, Sha256};
    manifest["files"]["routing.tar"]["sha256"] = format!("{:x}", Sha256::digest(&broken)).into();
    fs::write(&path, serde_json::to_vec(&manifest)?)?;
    validate(&moved, Some("index.bin"))?;
    fs::write(graph, bytes)?;
    fs::write(&path, &original)?;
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
