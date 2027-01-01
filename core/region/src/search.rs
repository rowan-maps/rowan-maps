use crate::{Region, format};
use anyhow::{Context, Result, ensure};
use rowan_features::{Category, FeatureId, Position, search_key, search_words};
use rowan_user::SearchProfile;
use rusqlite::{Connection, Rows, params};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

// Higher relevance first, then shorter distance and a stable feature ID.
type Rank = (Reverse<i32>, u32, i64);

mod categories;
mod corrections;
mod ranking;
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub struct SearchHit {
    pub feature_id: FeatureId,
    /// Original OSM `name`, if present.
    pub name: Option<String>,
    /// Normalized matching name or alias, or the query for a category-only hit.
    pub matched_key: String,
    pub category: Category,
    pub position: Position,
    pub distance_m: u32,
}

impl Region {
    /// Search offline by name, category, or both. A complete category phrase
    /// may precede or follow the name. The literal name is always searched too.
    /// Spelling, keyboard layout and transliteration alternatives can fill
    /// the list but never displace the first literal result.
    /// Queries with fewer than two letters or digits return no results.
    /// `center` is the map center in degrees × 10⁷.
    pub fn search(
        &mut self,
        query: &str,
        center: Position,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        self.search_with_profile(query, center, limit, &SearchProfile::default())
    }

    /// Use a current snapshot from `UserData::search_profile`. Familiarity
    /// changes distance tie-breaking, never membership or the displayed meters.
    pub fn search_with_profile(
        &mut self,
        query: &str,
        center: Position,
        limit: usize,
        profile: &SearchProfile,
    ) -> Result<Vec<SearchHit>> {
        search(
            &mut self.db,
            &mut self.search_words,
            query,
            center,
            limit,
            profile,
        )
    }
}

fn search(
    db: &mut Connection,
    dictionary: &mut Option<fst::Set<Vec<u8>>>,
    query: &str,
    center: Position,
    limit: usize,
    profile: &SearchProfile,
) -> Result<Vec<SearchHit>> {
    let query = search_key(query);
    let length = query
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(4)
        .count();
    if limit == 0 || length < 2 {
        return Ok(Vec::new());
    }
    ensure!(
        (-900_000_000..=900_000_000).contains(&center.lat_e7)
            && (-1_800_000_000..=1_800_000_000).contains(&center.lon_e7),
        "invalid search center"
    );
    if !db.table_exists(None, c"search_fts")? {
        let savepoint = db.savepoint()?;
        format::build_name_index(&savepoint)?;
        savepoint.commit()?;
    }
    // The top-five quota must not depend on the caller's display limit.
    let branch_limit = limit.max(5);
    let original = literal(db, &query, center, branch_limit, profile)?;
    let exact = original
        .first()
        .is_some_and(|(score, hit)| *score == CATEGORY_SCORE || hit.matched_key == query);
    if !original.is_empty() && (limit == 1 || length < 4 || (exact && original.len() >= limit)) {
        return Ok(original
            .into_iter()
            .take(limit)
            .map(|(_, hit)| hit)
            .collect());
    }
    let mut alternatives = Vec::new();
    for (alternative, penalty) in corrections::generate(db, dictionary, &query)? {
        let hits = literal(db, &alternative, center, branch_limit, profile)?;
        alternatives.push((penalty, hits));
    }
    Ok(ranking::merge(original, alternatives, exact, limit))
}

const CATEGORY_SCORE: i32 = 500;
type Scored = (i32, SearchHit);

fn literal(
    db: &Connection,
    query: &str,
    center: Position,
    limit: usize,
    profile: &SearchProfile,
) -> Result<Vec<Scored>> {
    let terms = search_words(query).collect::<Vec<_>>();
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let intent = categories::split(&terms);
    let mut results = Results {
        profile,
        center,
        limit,
        best: BTreeMap::new(),
        retained: HashMap::new(),
    };
    // Keep literal name matches even when the name contains a category word.
    let mut names = db.prepare_cached(
        "WITH wanted AS (SELECT value FROM json_each(?2))
         SELECT p.id, p.name, f.key, p.category, p.lon_e7, p.lat_e7
         FROM search_fts f
         CROSS JOIN search_names s ON s.key=f.key
         CROSS JOIN places p ON p.id=s.place_id
         WHERE search_fts MATCH ?1 AND (
            ?2 IS NULL OR p.category IN wanted OR EXISTS (
                SELECT 1 FROM extra_categories e
                WHERE e.place_id=p.id AND e.category IN wanted
            )
         )",
    )?;
    results.collect(
        names.query(params![expression(&terms), rusqlite::types::Null])?,
        query,
        &terms,
        false,
    )?;
    if let Some((categories, rest)) = intent {
        let wanted = serde_json::to_string(categories)?;
        if rest.is_empty() {
            // Scan the small secondary table separately, not once per place.
            let mut nearby = db.prepare_cached(
                "WITH wanted AS (SELECT value FROM json_each(?1))
                 SELECT id,name,NULL,category,lon_e7,lat_e7 FROM places WHERE category IN wanted
                 UNION ALL
                 SELECT p.id,p.name,NULL,p.category,p.lon_e7,p.lat_e7
                 FROM extra_categories e JOIN places p ON p.id=e.place_id
                 WHERE e.category IN wanted",
            )?;
            results.collect(nearby.query([wanted])?, query, rest, true)?;
        } else {
            results.collect(
                names.query(params![expression(rest), wanted])?,
                &rest.join(" "),
                rest,
                true,
            )?;
        }
    }
    Ok(results
        .best
        .into_iter()
        .map(|((Reverse(score), _, _), hit)| (score, hit))
        .collect())
}

fn expression(terms: &[&str]) -> String {
    // Only letters, digits and marks enter the quoted FTS expression.
    terms
        .iter()
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" AND ")
}

// Both search paths compete for the same bounded top list. A SQL LIMIT
// before ranking would discard nearby branches with larger IDs.
struct Results<'a> {
    profile: &'a SearchProfile,
    center: Position,
    limit: usize,
    best: BTreeMap<Rank, SearchHit>,
    retained: HashMap<i64, Rank>,
}

impl Results<'_> {
    fn collect(
        &mut self,
        mut rows: Rows<'_>,
        query: &str,
        terms: &[&str],
        by_category: bool,
    ) -> Result<()> {
        let Self {
            profile,
            center,
            limit,
            best,
            retained,
        } = self;
        while let Some(row) = rows.next()? {
            let id = row.get::<_, i64>(0)?;
            let name = row.get_ref(1)?.as_str_or_null()?;
            let matched = row.get_ref(2)?.as_str_or_null()?;
            let key = matched.unwrap_or(query);
            let category = format::category(row.get_ref(3)?.as_str()?)?;
            let position = Position {
                lon_e7: row.get(4)?,
                lat_e7: row.get(5)?,
            };
            let score = if !by_category {
                relevance(query, terms, key, name, category)
            } else if terms.is_empty() {
                // All category hits precede incidental name matches and tie on score.
                CATEGORY_SCORE
            } else {
                // Preserve full landmark names (340+). Within a category a bank
                // operator or brand counts as much as the primary name.
                if key.starts_with(query) { 330 } else { 300 }
            };
            let distance_m = distance(*center, position);
            let feature_id = FeatureId::from_raw(id).context("invalid place ID")?;
            let ranking_m =
                ranking::ranking_distance(profile, feature_id, category, score, distance_m);
            let rank = (Reverse(score), ranking_m, id);
            if best.len() == *limit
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
                    feature_id,
                    name: name.map(str::to_owned),
                    matched_key: key.to_owned(),
                    category,
                    position,
                    distance_m,
                },
            );
            if best.len() > *limit
                && let Some((_, removed)) = best.pop_last()
            {
                retained.remove(&removed.feature_id.raw());
            }
        }
        Ok(())
    }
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
