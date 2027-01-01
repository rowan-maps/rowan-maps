use super::*;
use rusqlite::params;

fn search(
    db: &mut Connection,
    query: &str,
    center: Position,
    limit: usize,
) -> Result<Vec<SearchHit>> {
    super::search(
        db,
        &mut None,
        query,
        center,
        limit,
        &SearchProfile::default(),
        None,
    )
}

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
fn street_search_uses_address_evidence_and_respects_bounds() -> Result<()> {
    let mut db = fixture()?;
    for (id, name, category, offset) in [
        (4, "Distant", "cafe", 9000),
        (8, "Near", "bakery", 10),
        (12, "Кафе на Невском", "cafe", 5),
        (16, "Other", "restaurant", 1),
        (20, "Pills", "pharmacy", 20),
        (24, "Market", "cafe", 40),
    ] {
        add(&db, id, name, category, CENTER.lon_e7 + offset, &[])?;
    }
    db.execute_batch("INSERT INTO extra_categories VALUES (8,1,'cafe')")?;
    format::build_name_index(&db)?;
    assert_eq!(
        search(&mut db, "кафе near", CENTER, 1)?[0].feature_id.raw(),
        8
    );
    db.execute_batch(include_str!(
        "../../../../tools/map-compiler/src/sqlite/addresses.sql"
    ))?;
    db.execute_batch("INSERT INTO metadata VALUES ('place_address_version',1);
        INSERT INTO streets VALUES (1,'Невский проспект'),(2,'Литейный проспект'),(3,'Садовая улица');
        CREATE VIRTUAL TABLE street_fts USING fts5(key);
        INSERT INTO street_fts(rowid,key) VALUES (1,'невский проспект'),(2,'литейный проспект'),(3,'садовая улица');
        INSERT INTO features VALUES (33,1,2,NULL,NULL,1);
        INSERT INTO addresses VALUES(1,'28',33,0,0,NULL,1),(1,'11/2',4,0,0,NULL,0);
        INSERT INTO place_addresses VALUES(1,4,NULL),(1,8,33),(2,12,NULL),(1,16,NULL),(2,20,NULL),(3,24,NULL)")?;
    let ids = |hits: Vec<SearchHit>| {
        hits.into_iter()
            .map(|h| h.feature_id.raw())
            .collect::<Vec<_>>()
    };
    for q in [
        "кафе на Невском",
        "кофейня на невском проспекте",
        "на невском кафе",
        "cafe on Nevsky",
        "kafe na nevskom",
        "rfat yf ytdcrjv",
    ] {
        assert_eq!(ids(search(&mut db, q, CENTER, 30)?), [4, 8], "{q}");
    }
    assert_eq!(ids(search(&mut db, "кафе на невском 28", CENTER, 30)?), [8]);
    assert_eq!(
        ids(search(&mut db, "кафе на невском, 11/2", CENTER, 30)?),
        [4]
    );
    assert!(search(&mut db, "кафе на невском 28а", CENTER, 30)?.is_empty());
    assert_eq!(
        ids(search(&mut db, "аптеки на литейном", CENTER, 30)?),
        [20]
    );
    assert_eq!(ids(search(&mut db, "кафе на садовой", CENTER, 30)?), [24]);
    assert_eq!(ids(search(&mut db, "кафе near", CENTER, 1)?), [8]);
    let area = SearchBounds {
        west: CENTER.lon_e7,
        east: CENTER.lon_e7 + 100,
        south: CENTER.lat_e7,
        north: CENTER.lat_e7,
        columns: 0,
        rows: 0,
    };
    assert_eq!(
        ids(super::search(
            &mut db,
            &mut None,
            "кафе на невском",
            CENTER,
            1,
            &SearchProfile::default(),
            Some(area)
        )?),
        [8]
    );
    Ok(())
}

#[test]
fn dense_viewport_keeps_leaders_and_covers_sparse_cells() -> Result<()> {
    let mut db = fixture()?;
    for i in 1..=90 {
        add(
            &db,
            i * 4,
            "Coffee",
            "cafe",
            CENTER.lon_e7 + i as i32 * 10,
            &["Coffee Shop"],
        )?;
    }
    // The usual nearest 30 (or even 90) would miss three quarters of the map.
    for (id, dx, dy) in [(400, -8000, 1000), (404, -8000, -1000), (408, 8000, -1000)] {
        add(&db, id, "Coffee", "cafe", CENTER.lon_e7 + dx, &[])?;
        db.execute(
            "UPDATE places SET lat_e7=? WHERE id=?",
            params![CENTER.lat_e7 + dy, id],
        )?;
    }
    format::build_name_index(&db)?;
    let bounds = SearchBounds {
        west: CENTER.lon_e7 - 10000,
        east: CENTER.lon_e7 + 10000,
        south: CENTER.lat_e7 - 2000,
        north: CENTER.lat_e7 + 2000,
        columns: 2,
        rows: 2,
    };
    for q in ["кофе", "Coffee", "Cofefe"] {
        let hits = super::search(
            &mut db,
            &mut None,
            q,
            CENTER,
            34,
            &SearchProfile::default(),
            Some(bounds),
        )?;
        let ids = hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>();
        assert_eq!(
            &ids[..30],
            (1..=30).map(|i| i * 4).collect::<Vec<_>>(),
            "{q}"
        );
        assert!(
            ids.len() <= 34 && [400, 404, 408].iter().all(|id| ids.contains(id)),
            "{q}: {ids:?}"
        );
    }
    Ok(())
}

#[test]
fn coverage_does_not_promote_a_weak_alias_to_fill_an_empty_cell() -> Result<()> {
    let mut db = fixture()?;
    for i in 1..=12 {
        add(
            &db,
            i * 4,
            "Coffee",
            "cafe",
            CENTER.lon_e7 + i as i32 * 10,
            &[],
        )?;
    }
    add(
        &db,
        100,
        "Hotel",
        "hotel",
        CENTER.lon_e7 - 5000,
        &["Coffee Hall"],
    )?;
    format::build_name_index(&db)?;
    let area = SearchBounds {
        west: CENTER.lon_e7 - 10000,
        east: CENTER.lon_e7 + 10000,
        south: CENTER.lat_e7,
        north: CENTER.lat_e7,
        columns: 2,
        rows: 1,
    };
    let hits = super::search(
        &mut db,
        &mut None,
        "coffee",
        CENTER,
        7,
        &SearchProfile::default(),
        Some(area),
    )?;
    assert_eq!(hits.len(), 5);
    assert!(hits.iter().all(|h| h.category == Category::Cafe));
    let invalid = SearchBounds {
        north: area.south - 1,
        ..area
    };
    assert!(
        super::search(
            &mut db,
            &mut None,
            "coffee",
            CENTER,
            7,
            &SearchProfile::default(),
            Some(invalid)
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn viewport_filters_names_categories_and_corrections_before_limiting() -> Result<()> {
    let mut db = fixture()?;
    for i in 1..=12 {
        add(
            &db,
            i * 4,
            "Coffee",
            "cafe",
            CENTER.lon_e7 + i as i32 * 1000,
            &[],
        )?;
    }
    format::build_name_index(&db)?;
    let bounds = SearchBounds {
        west: CENTER.lon_e7 + 11000,
        east: CENTER.lon_e7 + 12000,
        south: CENTER.lat_e7 - 10,
        north: CENTER.lat_e7 + 10,
        columns: 0,
        rows: 0,
    };
    for q in ["cof", "кафе", "cofefe", "кафе cof"] {
        let hits = super::search(
            &mut db,
            &mut None,
            q,
            CENTER,
            1,
            &SearchProfile::default(),
            Some(bounds),
        )?;
        assert_eq!(hits[0].feature_id.raw(), 44, "{q}");
    }
    Ok(())
}

#[test]
fn viewport_crossing_the_dateline_excludes_inland_matches() -> Result<()> {
    let mut db = fixture()?;
    for (id, longitude) in [(4, 0), (8, -1_799_000_000), (12, 1_799_000_000)] {
        add(&db, id, "Cafe", "cafe", longitude, &[])?;
    }
    format::build_name_index(&db)?;
    let bounds = SearchBounds {
        west: 1_790_000_000,
        east: -1_790_000_000,
        south: CENTER.lat_e7,
        north: CENTER.lat_e7,
        columns: 0,
        rows: 0,
    };
    let hits = super::search(
        &mut db,
        &mut None,
        "cafe",
        CENTER,
        10,
        &SearchProfile::default(),
        Some(bounds),
    )?;
    assert_eq!(
        hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
        [12, 8]
    );
    Ok(())
}

#[test]
fn familiarity_ranks_before_limiting_but_keeps_real_distances() -> Result<()> {
    use rowan_user::{Interaction, UserData};
    let mut db = fixture()?;
    let mut user = UserData::open(":memory:")?;
    for n in 1..=12 {
        add(
            &db,
            n * 4,
            "Пятёрочка",
            "supermarket",
            CENTER.lon_e7 + 90_000 + n as i32 * 4000,
            &[],
        )?;
    }
    format::build_name_index(&db)?;
    let favorite = FeatureId::from_raw(48).unwrap();
    for day in 0..12 {
        user.record(favorite, Interaction::View, day * 86400)?;
    }
    let profile = user.search_profile(11 * 86400)?;
    let mut dictionary = None;
    for query in ["пятерочка", "пятерчока", "pyaterochka", "магазин пятерочка"]
    {
        let hits = super::search(&mut db, &mut dictionary, query, CENTER, 2, &profile, None)?;
        assert_eq!(hits[0].feature_id, favorite, "{query}");
        assert!(hits[0].distance_m > hits[1].distance_m);
        assert_eq!(hits[1].feature_id.raw(), 4);
    }
    let moved = Position {
        lon_e7: CENTER.lon_e7 - 1_500_000,
        ..CENTER
    };
    let hits = super::search(
        &mut db,
        &mut dictionary,
        "пятерочка",
        moved,
        1,
        &profile,
        None,
    )?;
    assert_eq!(hits[0].feature_id.raw(), 4);
    Ok(())
}

#[test]
fn bookmark_only_breaks_relevant_ties_and_respects_service_limits() -> Result<()> {
    let mut db = fixture()?;
    let mut user = rowan_user::UserData::open(":memory:")?;
    for (id, name, category, offset) in [
        (4, "Север", "cafe", 90_000),
        (8, "Север", "cafe", 110_000),
        (12, "Северное сияние", "cafe", 100),
        (16, "Банк", "atm", 20_000),
        (20, "Банк", "atm", 50_000),
        (24, "Лавка", "bench", 10_000),
        (28, "Лавка", "bench", 11_000),
    ] {
        add(&db, id, name, category, CENTER.lon_e7 + offset, &[])?;
        if [8, 12, 20, 28].contains(&id) {
            user.set_bookmark(FeatureId::from_raw(id).unwrap(), true)?
        }
    }
    format::build_name_index(&db)?;
    let profile = user.search_profile(0)?;
    for (query, expected) in [("север", 8), ("банкомат", 16), ("скамейка", 24)]
    {
        let hits = super::search(&mut db, &mut None, query, CENTER, 1, &profile, None)?;
        assert_eq!(hits[0].feature_id.raw(), expected, "{query}");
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
        &["art java", "java"],
    )?;
    add(&db, 8, "Java", "cafe", CENTER.lon_e7 + 500, &["a java"])?;
    add(&db, 12, "Java Terrace", "cafe", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    let hits = search(&mut db, "java", CENTER, 3)?;
    assert_eq!(
        hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
        [8, 4, 12]
    );
    assert_eq!(hits[0].matched_key, "java");
    assert_eq!(hits[1].matched_key, "java");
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

#[test]
fn synonyms_find_nearby_unnamed_places_before_limiting() -> Result<()> {
    let mut db = fixture()?;
    for (id, lon) in [(4, CENTER.lon_e7 + 100_000), (8, CENTER.lon_e7)] {
        add(&db, id, "Bench", "bench", lon, &[])?;
    }
    db.execute_batch("DELETE FROM search_names; UPDATE places SET name=NULL;")?;
    format::build_name_index(&db)?;
    for q in ["Скамейка", "лавочки", "bench", "benches"] {
        let hits = search(&mut db, q, CENTER, 1)?;
        assert_eq!(hits.len(), 1, "{q}");
        assert_eq!(hits[0].feature_id.raw(), 8);
        assert!(hits[0].name.is_none());
    }
    let moved = Position {
        lon_e7: CENTER.lon_e7 + 100_000,
        ..CENTER
    };
    assert_eq!(search(&mut db, "лавочка", moved, 1)?[0].feature_id.raw(), 4);
    Ok(())
}

#[test]
fn category_and_name_use_secondary_categories_in_both_word_orders() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Север",
        "bakery",
        CENTER.lon_e7 + 500,
        &["Sever", "Север-Метрополь"],
    )?;
    db.execute("INSERT INTO extra_categories VALUES(4,1,'cafe')", [])?;
    add(&db, 8, "Север", "hotel", CENTER.lon_e7, &[])?;
    add(&db, 12, "Юг", "cafe", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    for q in ["кафе север", "север кофейня", "Coffee Shop Sev", "кофе сев"]
    {
        let hits = search(&mut db, q, CENTER, 10)?;
        assert_eq!(hits.len(), 1, "{q}");
        assert_eq!(hits[0].feature_id.raw(), 4);
        assert_eq!(hits[0].category, Category::Bakery);
    }
    for q in ["кафе", "кофе", "поесть", "food"] {
        let hits = search(&mut db, q, CENTER, 10)?;
        assert_eq!(
            hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
            [12, 4],
            "{q}"
        );
    }
    Ok(())
}

#[test]
fn category_filter_matches_an_operator_but_not_other_bank_facilities() -> Result<()> {
    let mut db = fixture()?;
    add(&db, 4, "Сбербанк", "bank", CENTER.lon_e7, &[])?;
    add(&db, 8, "Сбербанк", "atm", CENTER.lon_e7, &["ПАО Сбербанк"])?;
    db.execute("UPDATE places SET name=NULL WHERE id=8", [])?;
    add(&db, 12, "Другой банк", "atm", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    for q in ["банкомат сбер", "ATM СБЕР", "cash machine сбер"] {
        let hits = search(&mut db, q, CENTER, 10)?;
        assert_eq!(hits.len(), 1, "{q}");
        assert_eq!(hits[0].feature_id.raw(), 8);
        assert_eq!(hits[0].matched_key, "сбербанк");
    }
    Ok(())
}

#[test]
fn category_words_remain_searchable_as_names() -> Result<()> {
    let mut db = fixture()?;
    add(&db, 4, "Аптека", "restaurant", CENTER.lon_e7, &[])?;
    add(&db, 8, "Здоровье", "pharmacy", CENTER.lon_e7, &[])?;
    add(&db, 12, "Аптека", "pharmacy", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    let hits = search(&mut db, "аптека", CENTER, 10)?;
    let mut ids = hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>();
    ids.sort_unstable();
    assert_eq!(ids, [4, 8, 12]);
    assert!(
        literal(&db, "аптекам", CENTER, 10, &SearchProfile::default(), None)?
            .0
            .is_empty()
    );
    assert!(search(&mut db, "аптекаммм", CENTER, 10)?.is_empty());
    Ok(())
}

#[test]
fn transliterate_overlapping_vowels_and_reuse_the_regional_dictionary() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Петропавловская крепость",
        "castle",
        CENTER.lon_e7,
        &[],
    )?;
    add(&db, 8, "Россия", "hotel", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    let mut dictionary = None;
    let profile = SearchProfile::default();
    super::search(&mut db, &mut dictionary, "пет", CENTER, 5, &profile, None)?;
    assert!(dictionary.is_none());
    for (query, id) in [("petropavlovskaya krepost", 4), ("rossiya", 8)] {
        let hits = super::search(&mut db, &mut dictionary, query, CENTER, 5, &profile, None)?;
        assert_eq!(
            hits.first().map(|hit| hit.feature_id.raw()),
            Some(id),
            "{query}"
        );
        assert!(dictionary.is_some());
    }
    Ok(())
}

#[test]
fn correct_names_prefixes_categories_and_keyboard_layouts() -> Result<()> {
    let mut db = fixture()?;
    add(
        &db,
        4,
        "Государственный Эрмитаж",
        "museum",
        CENTER.lon_e7,
        &[],
    )?;
    add(&db, 8, "Пятёрочка", "supermarket", CENTER.lon_e7, &[])?;
    add(&db, 12, "Здоровье", "pharmacy", CENTER.lon_e7, &[])?;
    add(&db, 16, "Coffee", "cafe", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    for (q, id) in [
        ("эрметаж", 4),
        ("эрмтиаж", 4),
        ("гос эрмти", 4),
        ("ermitazh", 4),
        ("hermitazh", 4),
        ("'HVBNF;", 4),
        ("pyaterochka", 8),
        ("аптекаа", 12),
        ("апткеа здор", 12),
        ("сщаауу", 16),
    ] {
        let hits = search(&mut db, q, CENTER, 5)?;
        assert_eq!(hits.first().map(|h| h.feature_id.raw()), Some(id), "{q}");
    }
    Ok(())
}

#[test]
fn mix_alternatives_without_displacing_the_first_or_exact_hits() -> Result<()> {
    let mut db = fixture()?;
    for n in 1..=6 {
        add(
            &db,
            n * 4,
            "Apteka.ru",
            "pharmacy",
            CENTER.lon_e7 + n as i32 * 100_000,
            &[],
        )?;
    }
    add(&db, 28, "Здоровье", "pharmacy", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    for (q, expected) in [
        ("apteka", vec![4, 28, 8, 12, 16, 20, 24]),
        ("apt", vec![4, 8, 12, 16, 20, 24]),
        ("аптека", vec![28, 4, 8, 12, 16, 20, 24]),
    ] {
        for limit in 1..=8 {
            let hits = search(&mut db, q, CENTER, limit)?;
            assert_eq!(
                hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
                expected[..limit.min(expected.len())],
                "{q} limit {limit}"
            );
        }
    }
    Ok(())
}

#[test]
fn exact_primary_name_keeps_all_literal_matches_ahead_of_corrections() -> Result<()> {
    let mut db = fixture()?;
    add(&db, 4, "Sever", "hotel", CENTER.lon_e7 + 100_000, &[])?;
    add(&db, 8, "Sever Nord", "hotel", CENTER.lon_e7 + 200_000, &[])?;
    add(&db, 12, "Север", "cafe", CENTER.lon_e7, &[])?;
    format::build_name_index(&db)?;
    let hits = search(&mut db, "sever", CENTER, 3)?;
    assert_eq!(
        hits.iter().map(|h| h.feature_id.raw()).collect::<Vec<_>>(),
        [4, 8, 12]
    );
    Ok(())
}

#[test]
fn rank_category_by_distance_but_preserve_complete_landmark_names() -> Result<()> {
    let mut db = fixture()?;
    add(&db, 4, "Музей кофе", "museum", CENTER.lon_e7, &[])?;
    add(&db, 8, "Кофе", "cafe", CENTER.lon_e7 + 100_000, &[])?;
    add(&db, 12, "Север", "cafe", CENTER.lon_e7 + 1000, &[])?;
    add(&db, 16, "Русский Левша", "museum", CENTER.lon_e7, &[])?;
    add(
        &db,
        20,
        "Русский музей",
        "museum",
        CENTER.lon_e7 + 100_000,
        &[],
    )?;
    add(&db, 24, "Сбер", "atm", CENTER.lon_e7 + 100_000, &[])?;
    add(&db, 28, "Сбербанк", "atm", CENTER.lon_e7, &[])?;
    db.execute("UPDATE places SET name=NULL WHERE id=28", [])?;
    format::build_name_index(&db)?;
    for (query, id) in [
        ("кофе", 12),
        ("музей русск", 20),
        ("русский музей", 20),
        ("банкомат сбер", 28),
    ] {
        assert_eq!(
            search(&mut db, query, CENTER, 1)?[0].feature_id.raw(),
            id,
            "{query}"
        );
    }
    Ok(())
}
