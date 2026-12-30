use pmtiles::{PmTilesReader, TileType};
use std::{fs, path::Path, process::Command};

fn basemap(output: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_map-compiler"));
    command
        .args(["basemap", "--input", "tests/basemap.osm.pbf", "--output"])
        .arg(output);
    command
}

#[test]
fn rejects_conflicting_coastline_options() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("map.pmtiles");
    for flags in [
        &["--offline", "--refresh-ocean"][..],
        &["--inland", "--ocean", "sea.shp"],
        &["--inland", "--refresh-ocean"],
    ] {
        let result = basemap(&output).args(flags).output().unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&result.stderr).contains("cannot be used"));
    }
    assert!(!output.exists());
}

#[test]
fn offline_cache_miss_preserves_output() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("map.pmtiles");
    fs::write(&output, "previous").unwrap();
    let result = basemap(&output).arg("--offline").output().unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains(".rowan-cache"));
    assert_eq!(fs::read_to_string(output).unwrap(), "previous");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn failed_generation_does_not_replace_an_existing_archive() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("map.pmtiles");
    fs::write(&output, "previous").unwrap();
    let result = basemap(&output)
        .args(["--inland", "--tilemaker"])
        .arg(dir.path().join("missing-tilemaker"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("missing-tilemaker"));
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn incomplete_ocean_mask_fails_before_invoking_tilemaker() {
    let dir = tempfile::tempdir().unwrap();
    let ocean = dir.path().join("coast.shp");
    fs::write(&ocean, []).unwrap();
    let result = basemap(&dir.path().join("result.pmtiles"))
        .arg("--ocean")
        .arg(ocean)
        .args(["--tilemaker", "missing-tilemaker"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("coast.shx"));
}

#[test]
#[cfg(unix)]
fn an_invalid_archive_is_not_published_even_if_tilemaker_returns_success() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("fake tilemaker");
    fs::write(&program, "#!/bin/sh\nwhile [ \"$1\" != --output ]; do shift || exit 1; done\necho invalid > \"$2\"\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let output = dir.path().join("map.pmtiles");
    fs::write(&output, "previous").unwrap();
    let result = basemap(&output)
        .args(["--inland", "--tilemaker"])
        .arg(program)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid Tilemaker output"));
    assert_eq!(fs::read_to_string(output).unwrap(), "previous");
}

#[test]
#[ignore = "requires Tilemaker; set TILEMAKER to a binary path or install it on PATH"]
fn generates_multilingual_geometry_without_pois() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("test map.pmtiles");
    let result = basemap(&output)
        .args(["--inland", "--tilemaker"])
        .arg(std::env::var_os("TILEMAKER").unwrap_or_else(|| "tilemaker".into()))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let archive = PmTilesReader::new_with_path(&output).unwrap();
    assert_eq!(archive.get_header().tile_type, TileType::Mvt);
    let metadata: serde_json::Value =
        serde_json::from_str(&archive.get_metadata().unwrap()).unwrap();
    let layers = metadata["vector_layers"].as_array().unwrap();
    let layer = |name: &str| layers.iter().find(|layer| layer["id"] == name);
    for name in [
        "streets",
        "buildings",
        "addresses",
        "infrastructure",
        "street_labels",
    ] {
        assert_eq!(layer(name).unwrap()["fields"]["osm_type"], "String");
    }
    for name in ["pois", "public_transport", "ocean"] {
        assert!(layer(name).is_none());
    }
    let names = &layer("street_labels").unwrap()["fields"];
    for name in ["name", "name_en", "name_zh-Hant"] {
        assert_eq!(names[name], "String");
    }
    for name in ["name_ru", "name_signed", "name_etymology:wikidata"] {
        assert!(names.get(name).is_none());
    }
}
