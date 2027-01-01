use super::{corrections, distance, expression, validate_center};
use crate::Region;
use anyhow::{Context, Result, ensure};
use rowan_features::{FeatureId, Position, house_key, search_key, search_words};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};

pub(super) mod query;

#[cfg(test)]
mod tests;

/// A street segment or address, including objects without a `Place`.
#[derive(Debug, Clone)]
pub struct AddressHit {
    pub feature_id: FeatureId,
    pub street: String,
    /// Original OSM spelling. None for a street-only result.
    pub number: Option<String>,
    pub locality: Option<String>,
    pub position: Position,
    pub distance_m: u32,
}

impl Region {
    /// Resolve a saved address selection by its original ID, even when it
    /// has no place marker. Restrict lookups to the indexed street first.
    pub fn saved_address(&mut self, id: FeatureId) -> Result<Option<AddressHit>> {
        if !self.db.table_exists(None, c"addresses")? {
            return Ok(None);
        }
        let Some(details) = self.lookup(id)? else {
            return Ok(None);
        };
        let tags = &details.feature.tags;
        let line = details.feature.geometry_type == rowan_features::GeometryType::Line;
        let name = if line {
            tags.get("name")
        } else {
            tags.get("addr:street")
                .filter(|s| !s.trim().is_empty())
                .or_else(|| tags.get("addr:place"))
        };
        let Some(street) = name.map(|s| s.trim()) else {
            return Ok(None);
        };
        let sql = if line {
            "SELECT lon_e7,lat_e7 FROM street_segments WHERE street_id=(SELECT id FROM streets WHERE name=?) AND feature_id=?"
        } else {
            "SELECT lon_e7,lat_e7 FROM addresses WHERE street_id=(SELECT id FROM streets WHERE name=?) AND feature_id=?"
        };
        let position = self
            .db
            .prepare_cached(sql)?
            .query_row(params![street, id.raw()], |row| {
                Ok(Position {
                    lon_e7: row.get(0)?,
                    lat_e7: row.get(1)?,
                })
            })
            .optional()?;
        Ok(position.map(|position| AddressHit {
            feature_id: id,
            street: street.into(),
            number: tags.get("addr:housenumber").cloned().filter(|_| !line),
            locality: tags.get("addr:city").cloned(),
            position,
            distance_m: 0,
        }))
    }

    /// Search an optional v1 address index. Legacy catalogs have no address hits.
    pub fn search_addresses(
        &mut self,
        query: &str,
        center: Position,
        limit: usize,
    ) -> Result<Vec<AddressHit>> {
        self.search_addresses_in_bounds(query, center, limit, None)
    }

    pub fn search_addresses_in_bounds(
        &mut self,
        query: &str,
        center: Position,
        limit: usize,
        bounds: Option<super::SearchBounds>,
    ) -> Result<Vec<AddressHit>> {
        if limit == 0
            || query.len() > 1024
            || query
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .count()
                < 2
        {
            return Ok(vec![]);
        }
        validate_center(center)?;
        let version = self
            .db
            .prepare_cached("SELECT value FROM metadata WHERE key='address_index_version'")?
            .query_row([], |r| r.get::<_, i64>(0))
            .optional()?;
        let Some(version) = version else {
            return Ok(vec![]);
        };
        ensure!(version == 1, "unsupported address index version {version}");
        let input = search_key(&query.replace(',', " "));
        let cities = match &self.localities {
            Some(cities) => cities,
            None => {
                let mut cities = HashSet::new();
                let mut statement = self.db.prepare("SELECT name FROM localities")?;
                let mut rows = statement.query([])?;
                while let Some(row) = rows.next()? {
                    cities.insert(search_key(row.get_ref(0)?.as_str()?));
                }
                self.localities.insert(cities)
            }
        };
        let mut parsed = query::parse(&input, cities);
        let mut matches = lookup(&self.db, &parsed, center, bounds)?;
        // A leading numeral can be an ordinal without a written suffix
        // (`8 Советская`). Keep the house-first interpretation as well.
        if !parsed.number.is_empty()
            && parsed.number.chars().all(char::is_numeric)
            && input.split_whitespace().next() == Some(parsed.number.as_str())
            && !parsed.street.chars().any(|c| c.is_ascii_digit())
            && !parsed.street.is_empty()
        {
            let street = query::Query {
                street: format!("{} {}", parsed.number, parsed.street),
                number: String::new(),
                locality: parsed.locality,
            };
            matches.extend(candidates(&self.db, &street, center, bounds)?);
        }
        if matches.is_empty() && !parsed.street.is_empty() {
            for (street, _) in corrections::generate(
                &self.db,
                &mut self.street_words,
                &parsed.street,
                corrections::Vocabulary::Streets,
            )? {
                parsed.street = street;
                matches.extend(lookup(&self.db, &parsed, center, bounds)?);
            }
        }
        let mut hits = group(matches, limit);
        // Decompress only the final results, not every prefix candidate.
        for hit in &mut hits {
            if let Some(key) = &hit.number {
                let details = self
                    .lookup(hit.feature_id)?
                    .context("missing address feature")?;
                let number = details
                    .feature
                    .tags
                    .get("addr:housenumber")
                    .and_then(|value| value.split(';').find(|n| house_key(n) == *key))
                    .context("address number does not match source")?;
                hit.number = Some(number.trim().to_owned());
            }
        }
        Ok(hits)
    }
}

struct Candidate {
    hit: AddressHit,
    building: bool,
    rank: (bool, usize, u8, usize),
}

fn lookup(
    db: &Connection,
    q: &query::Query<'_>,
    center: Position,
    bounds: Option<super::SearchBounds>,
) -> Result<Vec<Candidate>> {
    let matches = candidates(db, q, center, bounds)?;
    if !matches.is_empty()
        || q.number.is_empty()
        || !q.street.chars().any(|c| ('а'..='я').contains(&c))
    {
        return Ok(matches);
    }
    // OSM and keyboard input sometimes mix visually identical Latin and
    // Cyrillic letters. Prefer the actual spelling and never change digits.
    for (from, to) in [
        ("abcehkmoptxy", "авсенкмортху"),
        ("авсенкмортху", "abcehkmoptxy"),
    ] {
        let (prefix, part) = q
            .number
            .split_at(q.number.rfind("лит").map_or(0, |i| i + "лит".len()));
        let mut number = prefix.to_owned();
        number.extend(part.chars().map(|c| {
            from.chars()
                .position(|v| v == c)
                .and_then(|i| to.chars().nth(i))
                .unwrap_or(c)
        }));
        if number != q.number {
            let other = query::Query {
                street: q.street.clone(),
                number,
                locality: q.locality,
            };
            let hits = candidates(db, &other, center, bounds)?;
            if !hits.is_empty() {
                return Ok(hits);
            }
        }
    }
    Ok(matches)
}

fn candidates(
    db: &Connection,
    q: &query::Query<'_>,
    center: Position,
    bounds: Option<super::SearchBounds>,
) -> Result<Vec<Candidate>> {
    let terms = query::terms(&q.street);
    if terms.is_empty() || terms.len() > 32 {
        return Ok(vec![]);
    }
    // Rank the spelling once per street. A common prefix can match thousands
    // of segments, so keep only local representatives for each spelling.
    let mut names = db.prepare_cached(
        "SELECT s.id,s.name,t.key FROM street_fts(?) t CROSS JOIN streets s ON s.id=t.rowid",
    )?;
    let mut streets = names.query([expression(&terms)])?;
    let mut statement = db.prepare_cached(if q.number.is_empty() {
        "SELECT feature_id,lon_e7,lat_e7,NULL,NULL,0 FROM street_segments WHERE street_id=?"
    } else {
        "SELECT a.feature_id,a.lon_e7,a.lat_e7,a.number,l.name,a.building
         FROM addresses a LEFT JOIN localities l ON l.id=a.locality_id
         WHERE a.street_id=? AND a.number>=? AND a.number<?"
    })?;
    let upper = format!("{}\u{10ffff}", q.number);
    let mut result = Vec::new();
    while let Some(street) = streets.next()? {
        let key = street.get_ref(2)?.as_str()?;
        // Numeric street tokens are not prefixes: 8th and 80th differ.
        if !terms.iter().all(|term| {
            search_words(key).any(|word| {
                if term.chars().all(char::is_numeric) {
                    word == *term
                } else {
                    word.starts_with(term)
                }
            })
        }) {
            continue;
        }
        let partial = terms
            .iter()
            .filter(|term| !search_words(key).any(|word| word == **term))
            .count();
        let extra = search_words(key).count().saturating_sub(terms.len());
        let id = street.get::<_, i64>(0)?;
        let mut rows = if q.number.is_empty() {
            statement.query([id])?
        } else {
            statement.query(params![id, q.number, upper])?
        };
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let locality = row.get::<_, Option<String>>(4)?;
            if let (Some(wanted), Some(city)) = (q.locality, &locality)
                && search_key(city) != wanted
            {
                continue;
            }
            let number = row.get::<_, Option<String>>(3)?;
            let Some(tier) = query::house_tier(&q.number, number.as_deref().unwrap_or("")) else {
                continue;
            };
            let position = Position {
                lon_e7: row.get(1)?,
                lat_e7: row.get(2)?,
            };
            validate_center(position).context("invalid address coordinates")?;
            if bounds.is_some_and(|area| !area.contains(position)) {
                continue;
            }
            let rank = (
                q.locality.is_some() && locality.is_none(),
                partial,
                tier,
                extra,
            );
            entries.push(Candidate {
                rank,
                building: row.get(5)?,
                hit: AddressHit {
                    feature_id: FeatureId::from_raw(row.get(0)?)
                        .context("invalid address feature ID")?,
                    street: street.get(1)?,
                    number,
                    locality,
                    position,
                    distance_m: distance(center, position),
                },
            });
        }
        if q.number.is_empty() {
            entries.sort_unstable_by_key(|c| (c.hit.distance_m, c.hit.feature_id.raw()));
            let mut anchors = Vec::new();
            entries.retain(|c| {
                // Include suppressed segments in the chain along a long avenue.
                let nearby = anchors
                    .iter()
                    .rev()
                    .any(|&p| distance(p, c.hit.position) <= 3000);
                anchors.push(c.hit.position);
                !nearby
            });
        }
        result.extend(entries);
    }
    Ok(result)
}

fn group(mut candidates: Vec<Candidate>, limit: usize) -> Vec<AddressHit> {
    // Visit buildings before tenant points, then restore distance ordering.
    candidates.sort_unstable_by_key(|c| {
        (
            !c.building,
            c.rank,
            c.hit.distance_m,
            c.hit.feature_id.raw(),
        )
    });
    let mut groups = HashMap::<_, Vec<&AddressHit>>::new();
    let mut retained = Vec::new();
    for candidate in &candidates {
        let hit = &candidate.hit;
        let nearby = groups.entry((&hit.street, &hit.number)).or_default();
        let duplicate = nearby.iter().rev().any(|other| {
            if other.feature_id == hit.feature_id {
                return true;
            }
            if candidate.building
                || matches!((&other.locality,&hit.locality),(Some(a),Some(b)) if a!=b)
            {
                return false;
            }
            hit.number.is_some() && distance(other.position, hit.position) <= 50
        });
        if duplicate {
            continue;
        }
        nearby.push(hit);
        retained.push(candidate);
    }
    retained.sort_unstable_by_key(|c| (c.rank, c.hit.distance_m, c.hit.feature_id.raw()));
    retained
        .into_iter()
        .take(limit)
        .map(|c| c.hit.clone())
        .collect()
}
