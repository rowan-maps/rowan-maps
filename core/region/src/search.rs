use crate::{Region, format};
use anyhow::{Context, Result, ensure};
use rowan_features::{Category, FeatureId, Position, search_key, search_words};
use rusqlite::Connection;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

// Higher relevance first, then shorter distance and a stable feature ID.
type Rank = (Reverse<i32>, u32, i64);

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub struct SearchHit {
    pub feature_id: FeatureId,
    /// Original OSM `name`, if present.
    pub name: Option<String>,
    /// Normalized name, translation, brand or other alias that matched.
    pub matched_key: String,
    pub category: Category,
    pub position: Position,
    pub distance_m: u32,
}

impl Region {
    /// Search offline by word prefixes in any order within a single name.
    /// Queries with fewer than two letters or digits return no results.
    /// `center` is the map center in degrees × 10⁷.
    pub fn search(
        &mut self,
        query: &str,
        center: Position,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        search(&mut self.db, query, center, limit)
    }
}

fn search(
    db: &mut Connection,
    query: &str,
    center: Position,
    limit: usize,
) -> Result<Vec<SearchHit>> {
    let query = search_key(query);
    if limit == 0
        || query
            .chars()
            .filter(|c| c.is_alphanumeric())
            .nth(1)
            .is_none()
    {
        return Ok(Vec::new());
    }
    ensure!(
        (-900_000_000..=900_000_000).contains(&center.lat_e7)
            && (-1_800_000_000..=1_800_000_000).contains(&center.lon_e7),
        "invalid search center"
    );
    let terms = search_words(&query).collect::<Vec<_>>();
    // Only letters, digits and marks enter the quoted FTS expression. Operators
    // such as OR and NOT in a user's query are ordinary words.
    let expression = terms
        .iter()
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" AND ");
    if !db.table_exists(None, c"search_fts")? {
        let savepoint = db.savepoint()?;
        format::build_name_index(&savepoint)?;
        savepoint.commit()?;
    }
    // Drive the join from matching names into the (key, place_id) primary key.
    // A SQL LIMIT here would discard nearby branches with larger IDs.
    let mut statement = db.prepare_cached(
        "SELECT p.id, p.name, f.key, p.category, p.lon_e7, p.lat_e7
         FROM search_fts f
         CROSS JOIN search_names s ON s.key=f.key
         CROSS JOIN places p ON p.id=s.place_id
         WHERE search_fts MATCH ?",
    )?;
    let mut rows = statement.query([expression])?;
    let mut best = BTreeMap::<Rank, SearchHit>::new();
    let mut retained = HashMap::<i64, Rank>::new();
    while let Some(row) = rows.next()? {
        let id = row.get::<_, i64>(0)?;
        let name = row.get_ref(1)?.as_str_or_null()?;
        let key = row.get_ref(2)?.as_str()?;
        let category = format::category(row.get_ref(3)?.as_str()?)?;
        let position = Position {
            lon_e7: row.get(4)?,
            lat_e7: row.get(5)?,
        };
        let score = relevance(&query, &terms, key, name, category);
        let distance_m = distance(center, position);
        let rank = (Reverse(score), distance_m, id);
        if best.len() == limit
            && best
                .last_key_value()
                .is_some_and(|(worst, _)| rank > *worst)
        {
            continue;
        }
        // A place can match several aliases. Only its best match is retained.
        if let Some(previous) = retained.get(&id) {
            if (*previous, best[previous].matched_key.as_str()) <= (rank, key) {
                continue;
            }
            best.remove(previous);
        }
        retained.insert(id, rank);
        best.insert(
            rank,
            SearchHit {
                feature_id: FeatureId::from_raw(id).context("invalid place ID")?,
                name: name.map(str::to_owned),
                matched_key: key.to_owned(),
                category,
                position,
                distance_m,
            },
        );
        if best.len() > limit
            && let Some((_, removed)) = best.pop_last()
        {
            retained.remove(&removed.feature_id.raw());
        }
    }
    Ok(best.into_values().collect())
}

fn relevance(
    query: &str,
    terms: &[&str],
    key: &str,
    name: Option<&str>,
    category: Category,
) -> i32 {
    use Category::*;
    let primary = name.map(search_key).unwrap_or_default();
    let text = if key == query && primary == key {
        400
    } else if key == query {
        370
    } else if primary != key {
        if key.starts_with(query) { 210 } else { 180 }
    } else if terms
        .iter()
        .all(|term| search_words(key).any(|word| word == *term))
    {
        350
    } else if terms.len() > 1 && search_words(key).count() == terms.len() {
        // Prefer a whole short name over a longer name that mentions it.
        340
    } else if key.starts_with(query) {
        320
    } else {
        290
    };
    // Search importance is distinct from classification and map display rank.
    let importance = match category {
        Museum | Castle | Theatre | Attraction | RailwayStation | SubwayStation | Park
        | Airport => 55,
        BusStop | TramStop | SubwayEntrance | FerryTerminal => -35,
        _ => 0,
    };
    text + importance - if primary.is_empty() { 70 } else { 0 }
}

fn distance(a: Position, b: Position) -> u32 {
    let radians = |v: i32| (f64::from(v) / 1e7).to_radians();
    let (lat1, lat2) = (radians(a.lat_e7), radians(b.lat_e7));
    let dlon = radians(b.lon_e7) - radians(a.lon_e7);
    let h =
        ((lat2 - lat1) * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon * 0.5).sin().powi(2);
    (12_742_000.0 * h.sqrt().min(1.0).asin()).round() as u32
}
