use fast_mvt::{MvtReaderRef, MvtValueRef};
use pmtiles::{PmTilesReader, TileCoord};
use rusqlite::Connection;
use std::{fs, path::Path, process::Command};

fn places(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_map-compiler"));
    command.current_dir(dir).args([
        "places",
        "--input",
        "features.sqlite",
        "--output",
        "places.pmtiles",
    ]);
    command
}

#[test]
fn rejects_unrelated_sqlite_without_replacing_output() {
    let dir = tempfile::tempdir().unwrap();
    Connection::open(dir.path().join("features.sqlite")).unwrap();
    let output = dir.path().join("places.pmtiles");
    fs::write(&output, "previous").unwrap();
    let result = places(dir.path()).output().unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(fs::read_to_string(output).unwrap(), "previous");
}

#[test]
fn empty_region_cannot_replace_a_valid_archive() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["features", "--input", "tests/unknown.osm.pbf", "--output"])
        .arg(dir.path().join("features.sqlite"))
        .output()?;
    assert!(result.status.success());
    let output = dir.path().join("places.pmtiles");
    fs::write(&output, "previous")?;
    let result = places(dir.path()).output()?;
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no displayable places"));
    assert_eq!(fs::read_to_string(output)?, "previous");
    Ok(())
}

#[test]
fn preserves_identity_and_distinct_translations_at_tile_edges() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Connection::open(dir.path().join("features.sqlite"))?;
    db.execute_batch(include_str!("../src/sqlite/schema.sql"))?;
    let dictionary = r#"{"name:ru":"Тест","name:zh-Hant":"測試","name:signed":"yes"}"#.as_bytes();
    let compressed =
        zstd::bulk::Compressor::with_dictionary(3, dictionary)?.compress(dictionary)?;
    db.execute(
        "INSERT INTO metadata VALUES ('compression_dictionary',?)",
        [dictionary],
    )?;
    db.execute(
        "INSERT INTO tag_sets VALUES (1,1,?),(2,0,x'7b7d')",
        [compressed],
    )?;
    db.execute_batch(r#"INSERT INTO metadata VALUES ('region_id','test'),('build_id','snapshot'),('classification_version',2);
    INSERT INTO features VALUES (40000000005,1,2,NULL,NULL,1),(8,1,0,0,0,2);
    INSERT INTO places VALUES(40000000005,0,0,'cafe','Тест'),(8,0,0,'bench',NULL);"#)?;
    let result = places(dir.path()).args(["--max-zoom", "16"]).output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let archive = PmTilesReader::new_with_path(dir.path().join("places.pmtiles"))?;
    let meta: serde_json::Value = serde_json::from_str(&archive.get_metadata()?)?;
    assert_eq!(meta["build_id"], "snapshot");
    assert_eq!(archive.get_header().min_zoom, 13);
    assert_eq!(meta["vector_layers"][0]["minzoom"], 13);
    let tile = |z: u8| {
        archive.get_tile_decompressed(TileCoord::new(z, 1 << (z - 1), 1 << (z - 1)).unwrap())
    };
    assert!(tile(12)?.is_none());
    let early = tile(13)?.unwrap();
    let reader = MvtReaderRef::new(&early)?;
    let layer = reader.layers().next().unwrap();
    assert_eq!(layer.name(), "places");
    assert_eq!(layer.features().count(), 1);
    let feature = layer.features().next().unwrap();
    assert_eq!(feature.id(), Some(40000000005));
    assert_eq!(
        feature.geometry()?,
        fast_mvt::MvtGeometry::Point((0, 0).into())
    );
    let tags = feature.properties_vec()?;
    assert_eq!(tags.len(), 4);
    assert!(tags.contains(&("name", MvtValueRef::String("Тест"))));
    assert!(tags.contains(&("name_zh-Hant", MvtValueRef::String("測試"))));
    assert!(tags.contains(&("category", MvtValueRef::String("cafe"))));
    assert!(tags.contains(&("rank", MvtValueRef::UInt(15))));
    let full = tile(16)?.unwrap();
    assert_eq!(
        MvtReaderRef::new(&full)?
            .layers()
            .next()
            .unwrap()
            .features()
            .count(),
        2
    );
    Ok(())
}
