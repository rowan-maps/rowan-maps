use super::*;
use crate::format::{Manifest, TagDecoder};
use rusqlite::params;

const CENTER: Position = Position {
    lon_e7: 0,
    lat_e7: 0,
};

fn fixture() -> Result<Region> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(include_str!(
        "../../../../../tools/map-compiler/src/sqlite/schema.sql"
    ))?;
    db.execute_batch(include_str!(
        "../../../../../tools/map-compiler/src/sqlite/addresses.sql"
    ))?;
    db.execute_batch("INSERT INTO metadata VALUES ('address_index_version',1);
        INSERT INTO streets VALUES (1,'Невский проспект'),(2,'8-я Советская улица'),(3,'9-я линия В.О.');
        INSERT INTO localities VALUES (1,'Город'),(2,'Новое Село');
        CREATE VIRTUAL TABLE street_fts USING fts5(key);
        INSERT INTO street_fts(rowid,key) VALUES (1,'невский проспект'),(2,'8-я советская улица'),(3,'9-я линия в.о.');
        INSERT INTO tag_sets VALUES (1,0,x'7b7d');
        INSERT INTO features VALUES (101,1,1,NULL,NULL,1),(105,1,1,NULL,NULL,1),(109,1,1,NULL,NULL,1);
        INSERT INTO features VALUES (113,1,1,NULL,NULL,1),(117,1,1,NULL,NULL,1);
        INSERT INTO street_segments VALUES (1,101,300,0),(1,105,200,0),(1,109,9000000,0),
        (1,113,200000,0),(1,117,400000,0);
        INSERT INTO features VALUES (121,1,1,NULL,NULL,1);
        INSERT INTO street_segments VALUES (2,121,0,0)")?;
    for (id, street, number, x, city, building) in [
        (4, 1, "20", 10, 1, true),
        (8, 1, "2 к3", 3000, 1, true),
        (12, 1, "2", 8000, 1, true),
        (16, 1, "2", 7950, 1, false),
        (20, 1, "2", 8100, 1, true),
        (24, 1, "2", 2000000, 2, true),
        (28, 2, "37/29", 0, 1, true),
        (32, 3, "12 к2 с1", 0, 1, true),
        (36, 1, "2 к2 литЩ", 6000, 1, true),
        (40, 1, "10А", 100, 1, true),
        (44, 1, "15 литA", 200, 1, true),
        (48, 2, "8", 500, 1, true),
    ] {
        let name: String =
            db.query_row("SELECT name FROM streets WHERE id=?", [street], |row| {
                row.get(0)
            })?;
        let tags =
            serde_json::to_vec(&serde_json::json!({"addr:housenumber":number,"addr:street":name}))?;
        db.execute("INSERT INTO tag_sets VALUES (?,0,?)", params![id, tags])?;
        db.execute(
            "INSERT INTO features VALUES (?,1,0,?,0,?)",
            params![id, x, id],
        )?;
        db.execute(
            "INSERT INTO addresses VALUES (?,?,?,?,0,?,?)",
            params![street, house_key(number), id, x, city, building],
        )?;
    }
    Ok(Region {
        manifest: Manifest {
            format_version: 1,
            region_id: "test".into(),
            build_id: "a".into(),
            compiler_version: "test".into(),
            osm_timestamp: None,
            bounds: [-1., -1., 1., 1.],
            files: Default::default(),
        },
        decoder: TagDecoder::new(&db)?,
        db,
        search_words: None,
        street_words: None,
        localities: None,
        place_buildings: None,
    })
}

#[test]
fn viewport_filters_before_grouping_and_saved_houses_need_no_place() -> Result<()> {
    let mut region = fixture()?;
    let area = super::super::SearchBounds {
        west: 299,
        east: 301,
        south: -1,
        north: 1,
        columns: 0,
        rows: 0,
    };
    let hits = region.search_addresses_in_bounds("невский", CENTER, 1, Some(area))?;
    assert_eq!(hits[0].feature_id.raw(), 101);
    let id = FeatureId::from_raw(8).unwrap();
    assert!(region.lookup(id)?.unwrap().place.is_none());
    let saved = region.saved_address(id)?.unwrap();
    assert_eq!(saved.street, "Невский проспект");
    assert_eq!(saved.number.as_deref(), Some("2 к3"));
    assert_eq!(saved.position.lon_e7, 3000);
    Ok(())
}

#[test]
fn tiers_precede_distance_and_limit_after_grouping() -> Result<()> {
    let mut region = fixture()?;
    for limit in 1..=6 {
        let hits = region.search_addresses("невский 2", CENTER, limit)?;
        assert_eq!(
            hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
            [12, 20, 24, 8, 36, 4][..limit]
        );
    }
    let hits = region.search_addresses("невский 2 Новое Село", CENTER, 10)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].feature_id.raw(), 24);
    assert_eq!(hits[0].locality.as_deref(), Some("Новое Село"));
    assert!(
        region
            .search_addresses("невский 2а", CENTER, 10)?
            .is_empty()
    );
    Ok(())
}

#[test]
fn street_variants_preserve_house_parts() -> Result<()> {
    let mut region = fixture()?;
    for (query, expected) in [
        ("пр-т невский д. 2 корпус 3", "2 к3"),
        ("2к3 невский пр.", "2 к3"),
        ("Невксий 2к3", "2 к3"),
        ("ytdcrbq 2к3", "2 к3"),
        ("nevskiy 2к3", "2 к3"),
        ("nevsky 2k3", "2 к3"),
        ("невский 10A", "10А"),
        ("невский 10 а", "10А"),
        ("невский 15 литера А", "15 литA"),
        ("невский 2 корпус 2 литера щ", "2 к2 литЩ"),
        ("невский 2 корп. 2 лит щ", "2 к2 литЩ"),
        ("8 советская 37/29", "37/29"),
        ("8-я Советская 8", "8"),
        ("8 Советская 8", "8"),
        ("советская 8-я 37/29", "37/29"),
        ("9 линия во 12 к2 стр 1", "12 к2 с1"),
    ] {
        let hits = region.search_addresses(query, CENTER, 5)?;
        assert_eq!(
            hits.first().and_then(|h| h.number.as_deref()),
            Some(expected),
            "{query}"
        );
    }
    let hits = region.search_addresses("невск", CENTER, 5)?;
    assert_eq!(
        hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
        [105, 109]
    );
    Ok(())
}

#[test]
fn numbered_street_without_a_house() -> Result<()> {
    let mut region = fixture()?;
    for query in ["8-я советская", "8 советская"] {
        let hits = region.search_addresses(query, CENTER, 5)?;
        assert_eq!(
            hits.first().map(|h| h.feature_id.raw()),
            Some(121),
            "{query}"
        );
    }
    Ok(())
}

#[test]
fn legacy_is_empty_but_broken_indexes_fail() -> Result<()> {
    let mut region = fixture()?;
    region.db.execute_batch("DROP TABLE street_fts")?;
    assert!(region.search_addresses("невский", CENTER, 5).is_err());
    region.db.execute_batch("UPDATE metadata SET value=2")?;
    assert!(region.search_addresses("невский", CENTER, 5).is_err());
    region.db.execute_batch("DELETE FROM metadata")?;
    assert!(region.search_addresses("невский", CENTER, 5)?.is_empty());
    Ok(())
}
