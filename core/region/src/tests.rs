use super::*;
use rusqlite::params;

fn catalog() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(include_str!(
        "../../../tools/map-compiler/src/sqlite/schema.sql"
    ))?;
    db.execute_batch(
        "INSERT INTO metadata VALUES ('region_id','test'),('build_id','a'),('classification_version',2);
         INSERT INTO tag_sets VALUES (1,0,x'7b7d'),(2,0,x'ff');
         INSERT INTO features VALUES (4,NULL,0,123,456,1),(5,2,1,NULL,NULL,2);",
    )?;
    Ok(db)
}

#[test]
fn rejects_unknown_schema_and_classifier_versions() -> Result<()> {
    let db = catalog()?;
    assert_eq!(format::catalog_ids(&db)?, ("test".into(), "a".into()));
    db.execute_batch("PRAGMA user_version=3")?;
    assert!(format::catalog_ids(&db).is_err());
    db.execute_batch(
        "PRAGMA user_version=2; UPDATE metadata SET value=3 WHERE key='classification_version'",
    )?;
    assert!(format::catalog_ids(&db).is_err());
    Ok(())
}

#[test]
fn corrupt_tags_fail_only_for_the_requested_feature() -> Result<()> {
    let db = catalog()?;
    let mut decoder = TagDecoder::new(&db)?;
    let unknown = lookup(&db, &mut decoder, FeatureId::from_raw(4).unwrap())?.unwrap();
    assert!(unknown.feature.osm_version.is_none());
    assert!(unknown.categories.is_empty());
    assert_eq!(
        unknown.position,
        Some(Position {
            lon_e7: 123,
            lat_e7: 456
        })
    );
    assert!(unknown.place.is_none());
    assert!(lookup(&db, &mut decoder, FeatureId::from_raw(5).unwrap()).is_err());
    assert!(lookup(&db, &mut decoder, FeatureId::from_raw(6).unwrap())?.is_none());
    Ok(())
}

#[test]
fn compressed_relation_keeps_source_tags_and_ordered_place_categories() -> Result<()> {
    let db = catalog()?;
    let dict = br#"{"amenity":"cafe","shop":"bakery","tourism":"hotel"}"#;
    let tags = r#"{"amenity":"cafe","shop":"bakery","tourism":"hotel","name":"Кафе","name:en":"Cafe","building":"yes"}"#;
    let compressed = zstd::bulk::Compressor::with_dictionary(3, dict)?.compress(tags.as_bytes())?;
    db.execute("INSERT INTO tag_sets VALUES (3,1,?)", [compressed])?;
    db.execute_batch(
        "INSERT INTO features VALUES (6,7,2,NULL,NULL,3);
         INSERT INTO places VALUES(6,123,456,'bakery','Кафе');
         INSERT INTO extra_categories VALUES (6,2,'hotel'),(6,1,'cafe');",
    )?;
    let id = FeatureId::from_raw(6).unwrap();
    assert!(lookup(&db, &mut TagDecoder::new(&db)?, id).is_err());
    db.execute(
        "INSERT INTO metadata VALUES ('compression_dictionary',?)",
        params![dict],
    )?;
    let result = lookup(&db, &mut TagDecoder::new(&db)?, id)?.unwrap();
    assert_eq!(result.feature.id, id);
    assert_eq!(result.feature.tags["name:en"], "Cafe");
    assert!(result.categories.contains(&Category::Building));
    assert_eq!(result.position, None);
    let place = result.place.unwrap();
    assert_eq!(place.feature_id, id);
    assert_eq!(
        place.categories,
        [Category::Bakery, Category::Cafe, Category::Hotel]
    );
    assert_eq!(
        place.position,
        Position {
            lon_e7: 123,
            lat_e7: 456
        }
    );
    Ok(())
}
