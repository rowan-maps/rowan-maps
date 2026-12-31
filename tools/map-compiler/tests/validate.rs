use anyhow::Result;
use fast_mvt::{MvtGeometry, MvtLayerBuilder};
use pmtiles::{PmTilesWriter, TileCoord, TileType};
use rusqlite::Connection;
use serde_json::json;
use std::{
    fs::{self, File},
    path::Path,
    process::Command,
};

fn validate(dir: &Path, error: Option<&str>) -> Result<()> {
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .current_dir(dir)
        .args([
            "validate",
            "--features",
            "features.sqlite",
            "--basemap",
            "base.pmtiles",
            "--places",
            "places.pmtiles",
        ])
        .output()?;
    let stderr = String::from_utf8_lossy(&result.stderr);
    if let Some(message) = error {
        assert_eq!(result.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains(message), "expected {message}: {stderr}");
    } else {
        assert!(result.status.success(), "{stderr}");
    }
    Ok(())
}

fn fixture(dir: &Path) -> Result<Connection> {
    let db = Connection::open(dir.join("features.sqlite"))?;
    db.execute_batch(include_str!("../src/sqlite/schema.sql"))?;
    db.execute_batch("INSERT INTO metadata VALUES ('region_id','test'),('build_id','a'),('classification_version',2);
        INSERT INTO tag_sets VALUES(1,0,x'7b7d');
        INSERT INTO features VALUES(5,1,2,NULL,NULL,1),(8,1,0,0,0,1);
        INSERT INTO places VALUES(5,0,0,'bench',NULL),(8,0,0,'bench',NULL);")?;
    let mut feature =
        MvtLayerBuilder::new("buildings")?.feature(&MvtGeometry::Point((0, 0).into()))?;
    feature.id(Some(1));
    feature.tag("osm_type", "way")?;
    let mut archive = PmTilesWriter::new(TileType::Mvt)
        .min_zoom(14)
        .max_zoom(14)
        .metadata(
            json!({"vector_layers":[{"id":"buildings","fields":{"osm_type":"String"}}]})
                .to_string(),
        )
        .create(File::create(dir.join("base.pmtiles"))?)?;
    archive.add_tile(TileCoord::new(14, 8192, 8192)?, &feature.end().encode())?;
    archive.finalize()?;
    Ok(db)
}

fn points(dir: &Path, ids: &[u64]) -> Result<()> {
    write_tile(dir, &point_layer(ids)?)
}

fn point_layer(ids: &[u64]) -> Result<Vec<u8>> {
    let mut layer = MvtLayerBuilder::new("places")?;
    for &id in ids {
        let mut feature = layer.feature(&MvtGeometry::Point((0, 0).into()))?;
        feature.id(Some(id));
        feature.tag("category", "bench")?;
        feature.tag_uint("rank", 18)?;
        layer = feature.end();
    }
    Ok(layer.encode())
}

fn write_tile(dir: &Path, bytes: &[u8]) -> Result<()> {
    let metadata = json!({
        "region_id":"test", "build_id":"a",
        "vector_layers":[{"id":"places","minzoom":14,"maxzoom":14,
            "fields":{"category":"String","rank":"Number","name":"String"}}]
    });
    let mut archive = PmTilesWriter::new(TileType::Mvt)
        .min_zoom(14)
        .max_zoom(14)
        .bounds(0., 0., 0., 0.)
        .metadata(metadata.to_string())
        .create(File::create(dir.join("places.pmtiles"))?)?;
    archive.add_tile(TileCoord::new(14, 8192, 8192)?, bytes)?;
    archive.finalize()?;
    Ok(())
}

#[test]
fn rejects_duplicate_layers_with_disjoint_ids() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fixture(dir.path())?;
    let bytes = [point_layer(&[5])?, point_layer(&[8])?].concat();
    write_tile(dir.path(), &bytes)?;
    validate(dir.path(), Some("duplicate layer"))
}

#[test]
fn rejects_incorrect_place_bounds() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fixture(dir.path())?;
    points(dir.path(), &[5, 8])?;
    let path = dir.path().join("places.pmtiles");
    let mut data = fs::read(&path)?;
    // PMTiles v3 maximum longitude, in units of 10^-7 degrees.
    data[110..114].copy_from_slice(&10_000_000_i32.to_le_bytes());
    fs::write(path, data)?;
    validate(dir.path(), Some("bounds"))
}

#[test]
fn rejects_catalog_without_the_name_mapping() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = fixture(dir.path())?;
    points(dir.path(), &[5, 8])?;
    db.execute_batch("DROP TABLE search_names")?;
    validate(dir.path(), Some("search_names"))
}

#[test]
fn rejects_stale_name_index() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = fixture(dir.path())?;
    points(dir.path(), &[5, 8])?;
    db.execute("INSERT INTO search_names VALUES('first',5)", [])?;
    rowan_region::format::build_name_index(&db)?;
    db.execute("UPDATE search_names SET key='second'", [])?;
    validate(dir.path(), Some("search_fts"))
}

#[test]
fn rejects_unknown_secondary_place_categories() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = fixture(dir.path())?;
    points(dir.path(), &[5, 8])?;
    db.execute(
        "INSERT INTO extra_categories VALUES(5,1,'unknown_category')",
        [],
    )?;
    validate(dir.path(), Some("unknown_category"))
}

#[test]
fn rejects_unreadable_tags_outside_the_place_catalog() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = fixture(dir.path())?;
    points(dir.path(), &[5, 8])?;
    db.execute_batch(
        "INSERT INTO tag_sets VALUES(2,0,x'ff');
        INSERT INTO features VALUES(12,1,0,0,0,2);",
    )?;
    validate(dir.path(), Some("tag set 2"))
}

#[test]
fn detects_duplicate_missing_and_displaced_places() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path();
    let db = fixture(path)?;
    points(path, &[5, 8])?;
    validate(path, None)?;
    points(path, &[5, 5])?;
    validate(path, Some("duplicate place 5"))?;
    points(path, &[5])?;
    validate(path, Some("missing place 8"))?;
    points(path, &[5, 8])?;
    db.execute("UPDATE places SET lon_e7=1000 WHERE id=8", [])?;
    validate(path, Some("coordinates"))?;
    db.execute("UPDATE places SET lon_e7=0, name='Changed' WHERE id=8", [])?;
    validate(path, Some("attributes"))?;
    Ok(())
}

#[test]
fn rejects_truncated_tiles_and_broken_catalog_links() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path();
    let db = fixture(path)?;
    points(path, &[5, 8])?;
    let file = File::options()
        .write(true)
        .open(path.join("places.pmtiles"))?;
    file.set_len(file.metadata()?.len() - 1)?;
    drop(file);
    validate(path, Some("places.pmtiles"))?;
    points(path, &[5, 8])?;
    db.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM tag_sets;")?;
    validate(path, Some("foreign key"))?;
    Ok(())
}

#[test]
fn rejects_mismatched_metadata_and_wrong_osm_type() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path();
    let db = fixture(path)?;
    points(path, &[5, 8])?;
    db.execute("UPDATE metadata SET value='b' WHERE key='build_id'", [])?;
    validate(path, Some("build_id"))?;
    db.execute_batch(
        "UPDATE metadata SET value='a' WHERE key='build_id';
        DELETE FROM places WHERE id=5; DELETE FROM features WHERE id=5;
        INSERT INTO features VALUES(4,1,0,0,0,1);",
    )?;
    points(path, &[8])?;
    validate(path, Some("way/1"))?;
    Ok(())
}
