use super::*;
use rusqlite::params;

const CENTER: Position = Position {
    lon_e7: 303_300_000,
    lat_e7: 599_300_000,
};

fn fixture() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(include_str!(
        "../../../../tools/map-compiler/src/sqlite/schema.sql"
    ))?;
    db.execute("INSERT INTO tag_sets VALUES (1,0,x'7b7d')", [])?;
    Ok(db)
}

fn add(
    db: &Connection,
    id: i64,
    name: &str,
    category: &str,
    lon: i32,
    aliases: &[&str],
) -> Result<()> {
    db.execute(
        "INSERT INTO features VALUES (?,1,0,?,?,1)",
        params![id, lon, CENTER.lat_e7],
    )?;
    db.execute(
        "INSERT INTO places VALUES(?,?,?,?,?)",
        params![id, lon, CENTER.lat_e7, category, name],
    )?;
    for key in std::iter::once(&name).chain(aliases) {
        db.execute(
            "INSERT INTO search_names VALUES (?,?)",
            params![search_key(key), id],
        )?;
    }
    Ok(())
}

#[test]
fn match_prefixes_in_one_name_and_deduplicate_places() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Государственный Эрмитаж",
        "museum",
        CENTER.lon_e7,
        &["Hermitage Museum", "Hermitage", "Эрмитаж Санкт-Петербурга"],
    )?;
    add(&db, 8, "Эрмитаж", "hotel", CENTER.lon_e7, &[])?;
    add(
        &db,
        12,
        "Coffeeshop Company",
        "cafe",
        CENTER.lon_e7,
        &["ООО «Кафе Арома»"],
    )?;
    format::build_name_index(&db)?;
    for q in [
        "эрм гос",
        "ГОС   ЭРМ",
        "herm",
        "mus-herm",
        "\"herm\"*",
        "эрмитаж",
    ] {
        let hits = search(&mut db, q, CENTER, 10)?;
        assert_eq!(hits[0].feature_id.raw(), 4, "{q}");
        assert_eq!(hits.iter().filter(|h| h.feature_id.raw() == 4).count(), 1);
    }
    assert!(search(&mut db, "coffee кафе", CENTER, 10)?.is_empty());
    Ok(())
}

#[test]
fn normalize_unicode_and_treat_fts_syntax_as_user_text() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Пятёрочка",
        "supermarket",
        CENTER.lon_e7,
        &["Café Nord", "咖啡"],
    )?;
    format::build_name_index(&db)?;
    for query in ["пятерочка", "  ПЯТЁРОЧКА ", "cafe\u{301}", "咖啡"] {
        assert_eq!(search(&mut db, query, CENTER, 1)?.len(), 1, "{query}");
    }
    for query in ["", "  ", "П", "*?!", "«п»", "ПЯТ OR missing", "NOT (пят*)"] {
        assert!(search(&mut db, query, CENTER, 10)?.is_empty(), "{query}");
    }
    assert!(search(&mut db, "пят", CENTER, 0)?.is_empty());
    Ok(())
}

#[test]
fn match_names_with_combining_marks_without_fts_phrase_errors() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "कानपुर",
        "hotel",
        CENTER.lon_e7,
        &["Га́ванский", "الْمَدِينَة"],
    )?;
    format::build_name_index(&db)?;
    for query in ["कानपुर", "कान", "га́ванский", "الْمَدِينَة"]
    {
        assert_eq!(search(&mut db, query, CENTER, 1)?.len(), 1, "{query}");
    }
    Ok(())
}

#[test]
fn prefer_primary_matches_and_keep_the_best_alias() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Hotel",
        "hotel",
        CENTER.lon_e7,
        &["art cafe", "cafe"],
    )?;
    add(&db, 8, "Cafe", "cafe", CENTER.lon_e7 + 500, &["a cafe"])?;
    add(&db, 12, "Cafe Terrace", "cafe", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    let hits = search(&mut db, "cafe", CENTER, 3)?;
    assert_eq!(
        hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
        [8, 4, 12]
    );
    assert_eq!(hits[0].matched_key, "cafe");
    assert_eq!(hits[1].matched_key, "cafe");
    assert_eq!(hits[1].name.as_deref(), Some("Hotel"));
    Ok(())
}

#[test]
fn prefer_a_short_name_over_nearby_objects_that_mention_it() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Западный павильон Михайловского замка",
        "museum",
        CENTER.lon_e7,
        &[],
    )?;
    add(
        &db,
        8,
        "Михайловский замок",
        "museum",
        CENTER.lon_e7 + 50_000,
        &[],
    )?;
    format::build_name_index(&db)?;
    for query in ["михайл зам", "зам михайл"] {
        let hits = search(&mut db, query, CENTER, 1)?;
        assert_eq!(hits[0].feature_id.raw(), 8);
    }
    Ok(())
}

#[test]
fn unnamed_places_keep_their_matching_key_and_distance_across_the_dateline() -> Result<()> {
    let mut db = fixture()?;
    add(&db, 4, "Shop", "convenience_store", -1_799_990_000, &[])?;
    db.execute("UPDATE places SET name=NULL, lat_e7=0", [])?;
    format::build_name_index(&db)?;
    let center = Position {
        lon_e7: 1_799_990_000,
        lat_e7: 0,
    };
    let hits = search(&mut db, "sho", center, 1)?;
    assert!(hits[0].name.is_none());
    assert_eq!(hits[0].matched_key, "shop");
    assert_eq!(hits[0].distance_m, 222);
    Ok(())
}

#[test]
fn rank_before_limiting_and_break_ties_by_id() -> Result<()> {
    let mut db = fixture()?;
    for n in 1..=250 {
        add(
            &db,
            n * 4,
            "Ozon",
            "pickup_point",
            CENTER.lon_e7 + (250 - n as i32) * 1000,
            &[],
        )?;
    }
    add(&db, 1004, "Ozon", "pickup_point", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    let hits = search(&mut db, "Ozon", CENTER, 2)?;
    assert_eq!(
        hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
        [1000, 1004]
    );
    let moved = Position {
        lon_e7: CENTER.lon_e7 + 249000,
        ..CENTER
    };
    assert_eq!(search(&mut db, "Ozon", moved, 1)?[0].feature_id.raw(), 4);
    Ok(())
}
