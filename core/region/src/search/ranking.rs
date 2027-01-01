use super::{Scored, SearchHit};
use std::{cmp::Reverse, collections::HashSet};

// Keep each branch's original ordering. Distance can narrow the gap between
// branches, but a nearby lower-ranked hit cannot jump ahead within one.
fn adjusted(hits: Vec<Scored>, penalty: i32) -> impl Iterator<Item = Scored> {
    let mut ceiling = i32::MAX;
    hits.into_iter().map(move |(score, hit)| {
        // A corrected category is at most as strong as an exact primary name.
        let score = if penalty == 0 { score } else { score.min(400) };
        let distance_cost =
            (15.0 * (1.0 + f64::from(hit.distance_m) / 300.0).log2()).round() as i32;
        ceiling = ceiling.min(score - penalty - distance_cost);
        (ceiling, hit)
    })
}

pub(super) fn merge(
    original: Vec<Scored>,
    alternatives: Vec<(i32, Vec<Scored>)>,
    exact: bool,
    limit: usize,
) -> Vec<SearchHit> {
    let mut seen: HashSet<_> = original.iter().map(|(_, hit)| hit.feature_id).collect();
    let mut extra: Vec<_> = alternatives
        .into_iter()
        .flat_map(|(penalty, hits)| adjusted(hits, penalty))
        .collect();
    extra.sort_by_key(|(score, _)| Reverse(*score));
    extra.retain(|(_, hit)| seen.insert(hit.feature_id));

    // Reserve up to four of the first five slots for literal matches.
    let allowance = 5 - original.len().min(4);
    let mut literal = adjusted(original, 0).peekable();
    let mut extra = extra.into_iter().peekable();
    let mut results = Vec::new();
    let mut inserted = 0;
    while results.len() < limit {
        let next = match (literal.peek(), extra.peek()) {
            (None, None) => break,
            (None, Some(_)) => extra.next(),
            (Some((base, _)), Some((candidate, _)))
                if !exact
                    && !results.is_empty()
                    && (results.len() >= 5 || inserted < allowance)
                    && candidate > base =>
            {
                inserted += 1;
                extra.next()
            }
            _ => literal.next(),
        };
        if let Some((_, hit)) = next {
            results.push(hit)
        }
    }
    results
}
