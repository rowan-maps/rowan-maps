use anyhow::{Result, ensure};
use rowan_features::{Feature, GeometryType, Position, house_key, search_key};
use rowan_region::format::{TagDecoder, Tags};
use rusqlite::{Connection, params};

pub(super) fn tag<'a>(tags: &'a Tags, key: &str) -> Option<&'a str> {
    tags.get(key).map(|s| s.trim()).filter(|s| !s.is_empty())
}

pub fn street_name(tags: &Tags) -> Option<&str> {
    match tag(tags, "highway")? {
        "no" | "construction" | "proposed" | "platform" | "raceway" | "steps" => None,
        kind if kind.ends_with("_link") => None,
        _ => tag(tags, "name"),
    }
}

pub(super) fn parent(tags: &Tags) -> Option<&str> {
    tag(tags, "addr:street").or_else(|| tag(tags, "addr:place"))
}

pub(super) fn numbers(tags: &Tags) -> impl Iterator<Item = String> + '_ {
    tag(tags, "addr:housenumber")
        .into_iter()
        .flat_map(|s| s.split(';'))
        .map(house_key)
        .filter(|n| !n.is_empty())
}

pub(super) fn building(tags: &Tags) -> bool {
    tag(tags, "building").is_some_and(|v| v != "no")
}

pub(super) fn street_id(db: &Connection, name: &str) -> Result<i64> {
    db.prepare_cached("INSERT OR IGNORE INTO streets(name) VALUES (?)")?
        .execute([name])?;
    Ok(db
        .prepare_cached("SELECT id FROM streets WHERE name=?")?
        .query_row([name], |r| r.get(0))?)
}

pub fn insert(db: &Connection, feature: &Feature, p: Position) -> Result<()> {
    let tags = &feature.tags;
    let id = feature.id.raw();
    if feature.geometry_type == GeometryType::Line {
        if let Some(name) = street_name(tags) {
            db.prepare_cached("INSERT INTO street_segments VALUES (?,?,?,?)")?
                .execute(params![street_id(db, name)?, id, p.lon_e7, p.lat_e7])?;
        }
        return Ok(());
    }
    let Some(name) = parent(tags) else {
        return Ok(());
    };
    for number in numbers(tags) {
        let city = tag(tags, "addr:city");
        if let Some(city) = city {
            db.prepare_cached("INSERT OR IGNORE INTO localities(name) VALUES (?)")?
                .execute([city])?;
        }
        db.prepare_cached(
            "INSERT INTO addresses VALUES (?,?,?,?,?,(SELECT id FROM localities WHERE name=?),?)
            ON CONFLICT(street_id,number,feature_id) DO NOTHING",
        )?
        .execute(params![
            street_id(db, name)?,
            number,
            id,
            p.lon_e7,
            p.lat_e7,
            city,
            building(tags)
        ])?;
    }
    Ok(())
}

pub fn finish(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE VIRTUAL TABLE street_fts USING fts5(
        key, columnsize=0, tokenize=\"unicode61 remove_diacritics 0 categories 'L* N* M* Co'\"
    )",
    )?;
    let mut streets = db.prepare("SELECT id,name FROM streets ORDER BY id")?;
    let mut insert = db.prepare("INSERT INTO street_fts(rowid,key) VALUES (?,?)")?;
    let mut rows = streets.query([])?;
    while let Some(row) = rows.next()? {
        insert.execute(params![
            row.get::<_, i64>(0)?,
            search_key(row.get_ref(1)?.as_str()?)
        ])?;
    }
    db.execute_batch(
        "INSERT INTO street_fts(street_fts) VALUES('optimize');
        INSERT INTO street_fts(street_fts) VALUES('integrity-check');
        INSERT INTO metadata VALUES ('address_index_version',1),
            ('address_count',(SELECT count(*) FROM addresses)),
            ('street_segment_count',(SELECT count(*) FROM street_segments))",
    )?;
    Ok(())
}

pub fn check_addresses(db: &Connection) -> Result<()> {
    let version: Option<i64> = db.query_row(
        "SELECT (SELECT value FROM metadata WHERE key='address_index_version')",
        [],
        |r| r.get(0),
    )?;
    if version.is_none() {
        let mut tables = db.prepare(
            "SELECT 1 FROM sqlite_schema WHERE name IN
            ('addresses','streets','street_fts','street_segments','localities')",
        )?;
        ensure!(!tables.exists([])?, "missing address index version");
        return Ok(());
    }
    ensure!(version == Some(1), "unsupported address index version");
    let counts_match = db.query_row(
        "SELECT (SELECT count(*) FROM addresses) IS (SELECT value FROM metadata WHERE key='address_count')
            AND (SELECT count(*) FROM street_segments) IS (SELECT value FROM metadata WHERE key='street_segment_count')",
        [], |row| row.get::<_,bool>(0))?;
    ensure!(counts_match, "address index count mismatch");
    let mut streets =
        db.prepare("SELECT s.name,t.key FROM streets s FULL JOIN street_fts t ON t.rowid=s.id")?;
    let mut rows = streets.query([])?;
    while let Some(row) = rows.next()? {
        ensure!(
            search_key(row.get_ref(0)?.as_str()?) == row.get_ref(1)?.as_str()?,
            "street_fts does not match streets"
        );
    }
    let mut decoder = TagDecoder::new(db)?;
    let mut query = db.prepare(
        "WITH entries AS (
        SELECT street_id,feature_id,lon_e7,lat_e7,number,locality_id,building FROM addresses
        UNION ALL SELECT street_id,feature_id,lon_e7,lat_e7,NULL,NULL,NULL FROM street_segments)
        SELECT e.feature_id,s.name,e.number,l.name,e.building,f.geometry_type,t.codec,t.tags,
            e.lon_e7 IS coalesce(f.lon_e7,p.lon_e7,e.lon_e7) AND e.lat_e7 IS coalesce(f.lat_e7,p.lat_e7,e.lat_e7)
        FROM entries e JOIN streets s ON s.id=e.street_id JOIN features f ON f.id=e.feature_id
        JOIN tag_sets t ON t.id=f.tag_set_id LEFT JOIN places p ON p.id=f.id LEFT JOIN localities l ON l.id=e.locality_id",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let tags = decoder.decode(row.get(6)?, row.get_ref(7)?.as_blob()?)?;
        let name = Some(row.get_ref(1)?.as_str()?);
        let line = row.get::<_, i32>(5)? == 1;
        let valid = if let Some(number) = row.get::<_, Option<String>>(2)? {
            !line
                && parent(&tags) == name
                && numbers(&tags).any(|n| n == number)
                && tag(&tags, "addr:city") == row.get::<_, Option<String>>(3)?.as_deref()
                && building(&tags) == row.get::<_, bool>(4)?
        } else {
            line && street_name(&tags) == name
        };
        ensure!(
            valid && row.get::<_, bool>(8)?,
            "address index mismatch for feature {}",
            row.get::<_, i64>(0)?
        );
    }
    Ok(())
}

#[test]
fn address_only_features_keep_individual_ids_and_original_tags() -> Result<()> {
    use rowan_features::FeatureId;
    let mut db = Connection::open_in_memory()?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    tx.execute_batch(include_str!("addresses.sql"))?;
    for (id, key, city) in [(4, "addr:street", "Город"), (8, "addr:place", "Село")] {
        let feature = Feature {
            id: FeatureId::from_raw(id).unwrap(),
            geometry_type: GeometryType::Point,
            osm_version: None,
            tags: [
                (key, "Озёрная"),
                ("addr:city", city),
                ("addr:housenumber", "2 корпус 3;2к3;10А"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        };
        let point = Position {
            lon_e7: id as i32 * 1000000,
            lat_e7: 0,
        };
        super::insert_feature(&tx, &feature, Some(point))?;
        insert(&tx, &feature, point)?;
    }
    finish(&tx)?;
    check_addresses(&tx)?;
    let rows = tx
        .prepare(
            "SELECT feature_id,l.name FROM street_fts('озер*')
        JOIN addresses a ON a.street_id=street_fts.rowid JOIN localities l ON l.id=a.locality_id
        WHERE number='2к3' ORDER BY feature_id",
        )?
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(rows, [(4, "Город".into()), (8, "Село".into())]);
    assert_eq!(
        tx.query_row("SELECT count(*) FROM addresses", [], |r| r.get::<_, i64>(0))?,
        4
    );
    assert!(!tx.prepare("SELECT 1 FROM places")?.exists([])?);
    for sql in [
        "UPDATE addresses SET number='7' WHERE number='10а'",
        "DELETE FROM addresses",
        "UPDATE street_fts SET key='другая'",
        "UPDATE addresses SET lon_e7=0",
    ] {
        tx.execute_batch("SAVEPOINT damage")?;
        tx.execute_batch(sql)?;
        assert!(check_addresses(&tx).is_err(), "{sql}");
        tx.execute_batch("ROLLBACK TO damage; RELEASE damage")?;
    }
    Ok(())
}
