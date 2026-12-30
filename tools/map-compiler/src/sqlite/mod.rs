mod compression;

use anyhow::{Context, Result, ensure};
use rowan_places::{Category, Place, PlaceId, search_key};
use rusqlite::{Connection, Transaction, params};
use std::{collections::BTreeSet, path::Path};

pub fn write(input: &Path, output: &Path, region: &str) -> Result<()> {
    let mut db = Connection::open(output)?;
    db.execute_batch("PRAGMA page_size=4096; PRAGMA foreign_keys=ON;")?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    let timestamp = crate::import(input, |place| {
        insert(&tx, &place).with_context(|| format!("importing {:?}", place.source))
    })?;
    tx.execute(
        "INSERT INTO metadata VALUES ('region_id', ?), ('build_id', ?),
            ('compiler_version', ?), ('classification_version', 1)",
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

fn category_name(category: Category) -> Result<String> {
    let serde_json::Value::String(name) = serde_json::to_value(category)? else {
        anyhow::bail!("expected a string category");
    };
    Ok(name)
}

fn insert(tx: &Transaction<'_>, place: &Place) -> Result<()> {
    let id = PlaceId::from_osm(place.source)
        .context("OSM ID outside the supported range")?
        .raw();
    let (primary, extra) = place.categories.split_first().context("missing category")?;
    tx.prepare_cached(
        "INSERT INTO places (id,osm_version,lon_e7,lat_e7,category,name,codec,tags)
                       VALUES (?,?,?,?,?,?,0,?)",
    )?
    .execute(params![
        id,
        place.osm_version,
        place.position.lon_e7,
        place.position.lat_e7,
        category_name(*primary)?,
        place.tags.get("name"),
        serde_json::to_vec(&place.tags)?
    ])?;
    for (i, &category) in extra.iter().enumerate() {
        tx.prepare_cached("INSERT INTO extra_categories VALUES (?,?,?)")?
            .execute(params![id, i + 1, category_name(category)?])?;
    }
    let mut names = tx.prepare_cached("INSERT INTO search_names VALUES (?,?)")?;
    let keys: BTreeSet<_> = place
        .tags
        .iter()
        .filter(|(k, _)| is_search_name(k))
        .flat_map(|(_, v)| v.split(';'))
        .map(search_key)
        .filter(|s| !s.is_empty())
        .collect();
    for key in keys {
        names.execute(params![key, id])?;
    }
    Ok(())
}

fn is_search_name(key: &str) -> bool {
    if matches!(
        key,
        "name"
            | "alt_name"
            | "loc_name"
            | "old_name"
            | "official_name"
            | "short_name"
            | "operator"
            | "brand"
    ) {
        return true;
    }
    // Include language/script/region variants, but not name:signed or name:etymology.
    let Some(locale) = key.strip_prefix("name:") else {
        return false;
    };
    let mut parts = locale.split('-');
    let language = parts.next().unwrap();
    (2..=3).contains(&language.len())
        && language.bytes().all(|c| c.is_ascii_lowercase())
        && parts.all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rowan_places::{OsmId, OsmType, Position};

    #[test]
    fn aliases_are_deduplicated_per_object_without_modifying_tags() {
        let mut db = Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch(include_str!("schema.sql")).unwrap();
        let mut place = Place {
            source: OsmId {
                osm_type: OsmType::Node,
                osm_id: 1,
            },
            osm_version: None,
            position: Position {
                lon_e7: 0,
                lat_e7: 0,
            },
            categories: vec![Category::Cafe],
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
        for id in [1, 2] {
            place.source.osm_id = id;
            insert(&tx, &place).unwrap();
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
                "SELECT tags FROM places WHERE osm_version IS NULL LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, serde_json::to_vec(&place.tags).unwrap());
    }
}
