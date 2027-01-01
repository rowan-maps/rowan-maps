use super::{MatchKind, Results, addresses::query, corrections, expression};
use anyhow::Result;
use rusqlite::{Connection, params};
use std::collections::HashSet;

pub(super) fn qualified(rest: &[&str]) -> bool {
    matches!(rest.first(), Some(&"на" | &"по" | &"on"))
}

// Keep the literal spelling as a separate FTS alternative. Match full
// adjective endings rather than reducing Невском to the ambiguous невск*.
fn nominative(word: &str) -> String {
    match word {
        "проспекте" | "проспекту" => "проспект".into(),
        "улице" => "улица".into(),
        "переулке" | "переулку" => "переулок".into(),
        "площади" => "площадь".into(),
        "бульваре" | "бульвару" => "бульвар".into(),
        "линии" => "линия".into(),
        _ => {
            for (ending, replacement) in [
                ("ском", "ский"),
                ("скому", "ский"),
                ("цком", "цкий"),
                ("цкому", "цкий"),
                ("ном", "ный"),
                ("ному", "ный"),
                ("ой", "ая"),
                ("ей", "яя"),
            ] {
                if let Some(stem) = word.strip_suffix(ending)
                    && stem.chars().count() >= 2
                {
                    return format!("{stem}{replacement}");
                }
            }
            word.into()
        }
    }
}

/// Returns whether a street was resolved, independently of place count.
pub(super) fn collect(
    db: &Connection,
    results: &mut Results<'_>,
    input: &str,
    wanted: &str,
    rest: &[&str],
) -> Result<bool> {
    let explicit = qualified(rest);
    let rest = if explicit { &rest[1..] } else { rest };
    if rest.is_empty() || rest.len() > 12 || !db.table_exists(None, c"place_addresses")? {
        return Ok(false);
    }
    // The terms are borrowed from input. Keep the original separators
    // between them (`11/2`, `28-30`, `пр-т`) when parsing the address.
    let offset = |word: &str| word.as_ptr() as usize - input.as_ptr() as usize;
    let last = rest[rest.len() - 1];
    let text = input[offset(rest[0])..offset(last) + last.len()].replace(',', " ");
    let parsed = query::parse(&text, &HashSet::new());
    let terms = query::terms(&parsed.street);
    if !terms.iter().any(|w| w.chars().count() >= 3) {
        return Ok(false);
    }
    let mut variants = vec![expression(&terms)];
    if explicit {
        let forms: Vec<_> = terms
            .iter()
            .map(|w| {
                if w.chars().all(|c| c.is_ascii_alphabetic()) {
                    nominative(&corrections::transliterate_street(w))
                } else {
                    nominative(w)
                }
            })
            .collect();
        let normalized = expression(&forms.iter().map(String::as_str).collect::<Vec<_>>());
        if normalized != variants[0] {
            variants.push(normalized)
        }
    }
    let mut names = db.prepare_cached("SELECT rowid FROM street_fts WHERE street_fts MATCH ?")?;
    let mut ids = names.query([variants.join(" OR ")])?;
    let mut places = db.prepare_cached(
        "WITH wanted AS (SELECT value FROM json_each(?1))
         SELECT p.id,p.name,NULL,p.category,p.lon_e7,p.lat_e7,a.building_id IS NOT NULL
         FROM place_addresses a CROSS JOIN places p ON p.id=a.place_id
         WHERE a.street_id=?2 AND (p.category IN wanted OR EXISTS (
             SELECT 1 FROM extra_categories e WHERE e.place_id=p.id AND e.category IN wanted))
         AND (?3='' OR EXISTS (SELECT 1 FROM addresses h WHERE h.street_id=a.street_id
             AND h.number=?3 AND h.feature_id=coalesce(a.building_id,a.place_id)))",
    )?;
    let mut found = false;
    while let Some(row) = ids.next()? {
        found = true;
        let rows = places.query(params![wanted, row.get::<_, i64>(0)?, parsed.number])?;
        results.collect(rows, input, &[], MatchKind::Street)?;
    }
    Ok(found)
}
