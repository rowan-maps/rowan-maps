mod compression;

use anyhow::{Context, Result, ensure};
use rowan_features::{Category, Feature, GeometryType, Place, Position, search_key};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(crate) type Tags = BTreeMap<String, String>;

pub(crate) fn tag_decoder(db: &Connection) -> Result<impl FnMut(i32, &[u8]) -> Result<Tags>> {
    let dictionary: Option<Vec<u8>> = db
        .query_row(
            "SELECT value FROM metadata WHERE key='compression_dictionary'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut decoder = dictionary
        .as_deref()
        .map(zstd::bulk::Decompressor::with_dictionary)
        .transpose()?;
    Ok(move |codec, raw: &[u8]| {
        let decoded;
        let tags = match codec {
            0 => raw,
            1 => {
                decoded = decoder
                    .as_mut()
                    .context("missing compression dictionary")?
                    .decompress(raw, 32 * 1024 * 1024)?;
                &decoded
            }
            _ => anyhow::bail!("unsupported tag codec {codec}"),
        };
        Ok(serde_json::from_slice(tags)?)
    })
}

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
    let timestamp = crate::import::places(input, |feature, place| {
        insert_place(&tx, feature, place)
            .with_context(|| format!("importing place {:?}", feature.id.osm()))
    })?;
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
    let keys: BTreeSet<_> = feature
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
    use rowan_features::FeatureId;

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
