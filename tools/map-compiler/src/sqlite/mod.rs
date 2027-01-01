mod addresses;
mod compression;
mod place_addresses;
pub use addresses::{check_addresses, street_name};
pub use place_addresses::check as check_place_addresses;

use anyhow::{Context, Result, ensure};
use rowan_features::{Feature, GeometryType, Place, Position, search_key, search_words};
use rowan_region::format::category_name;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::{collections::BTreeSet, path::Path};

pub fn write(input: &Path, output: &Path, region: &str) -> Result<()> {
    let mut db = Connection::open(output)?;
    db.execute_batch("PRAGMA page_size=4096; PRAGMA foreign_keys=ON;")?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    // Index the canonical JSON only while importing. No in-memory table of all
    // unique tags and no duplicate copy of the payloads in the shipped database.
    tx.execute_batch("CREATE UNIQUE INDEX raw_tags ON tag_sets(tags)")?;
    crate::import::features(input, |item, position| {
        insert_feature(&tx, &item.feature, position)
            .with_context(|| format!("importing feature {:?}", item.feature.id.osm()))
    })?;
    tx.execute_batch("DROP INDEX raw_tags")?;
    tx.execute_batch(include_str!("addresses.sql"))?;
    let mut links = place_addresses::PlaceAddresses::default();
    let timestamp = crate::import::positioned(
        input,
        crate::features::Scope::Catalog,
        |item, position, shape| {
            addresses::insert(&tx, &item.feature, position)?;
            if let Some(shape) = shape {
                links.building(&tx, &item.feature, shape)?;
            }
            if item.categories.is_empty() || item.feature.geometry_type == GeometryType::Line {
                return Ok(());
            }
            item.emit(position, &mut |feature, place| {
                insert_place(&tx, feature, place)
                    .with_context(|| format!("importing place {:?}", feature.id.osm()))?;
                links.place(&tx, feature, position, &place.categories)
            })
        },
    )?;
    links.finish(&tx)?;
    addresses::finish(&tx)?;
    tx.execute(
        "INSERT INTO metadata VALUES ('region_id', ?), ('build_id', ?),
            ('compiler_version', ?), ('classification_version', 2)",
        params![
            region,
            uuid::Uuid::new_v4().to_string(),
            env!("CARGO_PKG_VERSION")
        ],
    )?;
    if let Some(seconds) = timestamp {
        tx.execute(
            "INSERT INTO metadata VALUES ('osm_timestamp', ?)",
            [seconds],
        )?;
    }
    rowan_region::format::build_name_index(&tx)?;
    compression::compress_tags(&tx)?;
    tx.commit()?;
    db.execute_batch("VACUUM")?;
    let result: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(result == "ok", "SQLite integrity check: {result}");
    ensure!(
        !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "broken foreign key"
    );
    db.close().map_err(|(_, err)| err)?;
    Ok(())
}

fn insert_feature(
    tx: &Transaction<'_>,
    feature: &Feature,
    position: Option<Position>,
) -> Result<()> {
    // Tags are a BTreeMap, so the byte representation is independent of PBF tag order.
    let tags = serde_json::to_vec(&feature.tags)?;
    let existing = tx
        .prepare_cached("SELECT id FROM tag_sets WHERE tags=?")?
        .query_row([&tags], |row| row.get::<_, i64>(0))
        .optional()?;
    let tag_set_id = match existing {
        Some(id) => id,
        None => tx
            .prepare_cached("INSERT INTO tag_sets (codec,tags) VALUES (0,?)")?
            .insert([&tags])?,
    };
    let geometry = match feature.geometry_type {
        GeometryType::Point => 0,
        GeometryType::Line => 1,
        GeometryType::Area => 2,
    };
    tx.prepare_cached(
        "INSERT INTO features (id,osm_version,geometry_type,lon_e7,lat_e7,tag_set_id)
                       VALUES (?,?,?,?,?,?)",
    )?
    .execute(params![
        feature.id.raw(),
        feature.osm_version,
        geometry,
        position.map(|p| p.lon_e7),
        position.map(|p| p.lat_e7),
        tag_set_id
    ])?;
    Ok(())
}

fn insert_place(tx: &Transaction<'_>, feature: &Feature, place: &Place) -> Result<()> {
    ensure!(
        feature.id == place.feature_id,
        "place does not reference its source feature"
    );
    let id = feature.id.raw();
    let (primary, extra) = place.categories.split_first().context("missing category")?;
    tx.prepare_cached("INSERT INTO places (id,lon_e7,lat_e7,category,name) VALUES (?,?,?,?,?)")?
        .execute(params![
            id,
            place.position.lon_e7,
            place.position.lat_e7,
            category_name(*primary)?,
            feature.tags.get("name")
        ])?;
    for (i, &category) in extra.iter().enumerate() {
        tx.prepare_cached("INSERT INTO extra_categories VALUES (?,?,?)")?
            .execute(params![id, i + 1, category_name(category)?])?;
    }
    let mut names = tx.prepare_cached("INSERT INTO search_names VALUES (?,?)")?;
    let mut keys = BTreeSet::new();
    for (tag, value) in &feature.tags {
        let is_name = if *primary == rowan_features::Category::Building {
            is_building_name(tag)
        } else {
            is_object_name(tag)
        };
        if !is_name && !matches!(tag.as_str(), "operator" | "brand") {
            continue;
        }
        for key in value.split(';').map(search_key).filter(|s| !s.is_empty()) {
            if is_name && let Some(alias) = business_centre_alias(&key) {
                keys.insert(alias);
            }
            keys.insert(key);
        }
    }
    for key in keys {
        names.execute(params![key, id])?;
    }
    Ok(())
}

// Index the alternate prefix within a single name, keeping the OSM title
// and the distinction between e.g. a business centre and a shop intact.
fn business_centre_alias(key: &str) -> Option<String> {
    let mut words = search_words(key);
    let prefix = match words.next()? {
        "бц" => "бизнес центр",
        "бизнесцентр" => "бц",
        "бизнес" if words.next()? == "центр" => "бц",
        _ => return None,
    };
    let mut alias = prefix.to_owned();
    for word in words {
        alias.push(' ');
        alias.push_str(word);
    }
    Some(alias)
}

pub(crate) fn is_building_name(key: &str) -> bool {
    matches!(key, "building:name" | "addr:housename") || is_object_name(key)
}

fn is_object_name(key: &str) -> bool {
    if matches!(
        key,
        "name" | "alt_name" | "loc_name" | "old_name" | "official_name" | "short_name"
    ) {
        return true;
    }
    name_locale(key).is_some()
}

// Include language/script/region variants, but not name:signed or name:etymology.
pub(crate) fn name_locale(key: &str) -> Option<&str> {
    let locale = key.strip_prefix("name:")?;
    let mut parts = locale.split('-');
    let language = parts.next().unwrap();
    ((2..=3).contains(&language.len())
        && language.bytes().all(|c| c.is_ascii_lowercase())
        && parts.all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric())))
    .then_some(locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rowan_features::{Category, FeatureId};

    #[test]
    fn business_centres_match_full_and_abbreviated_names_without_becoming_markers() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        let tx = db.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        for (id, name) in [(29441558, "Бизнес-центр «Бенуа»"), (29441574, "БЦ Бенуа")]
        {
            let feature = Feature {
                id: FeatureId::from_raw(id).unwrap(),
                osm_version: Some(1),
                geometry_type: GeometryType::Area,
                tags: [
                    ("name".to_owned(), name.to_owned()),
                    ("building".to_owned(), "office".to_owned()),
                ]
                .into(),
            };
            let place = Place {
                feature_id: feature.id,
                position: Position {
                    lon_e7: 303_000_000,
                    lat_e7: 600_000_000,
                },
                categories: vec![Category::Building],
            };
            insert_feature(&tx, &feature, None)?;
            insert_place(&tx, &feature, &place)?;
        }
        rowan_region::format::build_name_index(&tx)?;
        for query in ["бизнес* AND центр* AND бенуа*", "бц* AND бенуа*"] {
            let mut statement = tx.prepare(
                "SELECT DISTINCT place_id FROM search_fts JOIN search_names USING(key)
                WHERE search_fts MATCH ? ORDER BY place_id",
            )?;
            let ids = statement
                .query_map([query], |row| row.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            assert_eq!(ids, [29441558, 29441574], "{query}");
        }
        assert!(crate::places::read_points(&tx)?.0.is_empty());
        Ok(())
    }

    #[test]
    fn aliases_are_deduplicated_per_object_without_modifying_tags() {
        let mut db = Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch(include_str!("schema.sql")).unwrap();
        let mut feature = Feature {
            id: FeatureId::from_raw(4).unwrap(),
            osm_version: None,
            geometry_type: GeometryType::Point,
            tags: [
                ("name", "Ёлки   Палки"),
                ("alt_name", "ЁЛКИ ПАЛКИ; Старое имя ;"),
                ("name:zh-Hant", "咖啡"),
                ("name:signed", "yes"),
                ("name:etymology:wikidata", "Q1"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        };
        for id in [4, 8] {
            feature.id = FeatureId::from_raw(id).unwrap();
            let place = Place {
                feature_id: feature.id,
                position: Position {
                    lon_e7: 0,
                    lat_e7: 0,
                },
                categories: vec![Category::Cafe],
            };
            insert_feature(&tx, &feature, Some(place.position)).unwrap();
            insert_place(&tx, &feature, &place).unwrap();
        }
        let mut stmt = tx
            .prepare("SELECT key FROM search_names ORDER BY key,place_id")
            .unwrap();
        let keys: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            keys,
            [
                "елки палки",
                "елки палки",
                "старое имя",
                "старое имя",
                "咖啡",
                "咖啡"
            ]
        );
        let raw: Vec<u8> = tx
            .query_row(
                "SELECT tags FROM features JOIN tag_sets ON tag_set_id=tag_sets.id WHERE osm_version IS NULL LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, serde_json::to_vec(&feature.tags).unwrap());
    }
}
