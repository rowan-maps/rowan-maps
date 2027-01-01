use rowan_features::{house_key, search_words};
use std::collections::HashSet;

pub(in crate::search) struct Query<'a> {
    pub street: String,
    pub number: String,
    pub locality: Option<&'a str>,
}

fn starts_number(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_digit())
        && !["-я", "-й", "-ая", "-ый", "-е", "-ое"]
            .iter()
            .any(|suffix| s.ends_with(suffix))
}

// Recognize separate markers before normalizing the complete house number.
fn part_len(words: &[&str]) -> usize {
    let word = words[0].trim_end_matches('.');
    let separate = matches!(
        word,
        "к" | "с"
            | "k"
            | "c"
            | "соор"
            | "корпус"
            | "корп"
            | "строение"
            | "стр"
            | "лит"
            | "литера"
            | "литер"
    );
    if separate {
        return 1 + usize::from(
            words
                .get(1)
                .is_some_and(|v| starts_number(v) || v.chars().count() <= 3),
        );
    }
    let token = house_key(word);
    usize::from(
        ["к", "с", "k", "c", "соор"]
            .iter()
            .any(|p| token.strip_prefix(p).is_some_and(starts_number))
            || token
                .strip_prefix("лит")
                .is_some_and(|s| s.chars().take_while(|c| c.is_alphabetic()).count() <= 2),
    )
}

// Find the complete house span before tokenizing punctuation. This keeps
// `37/29` distinct from `37`, and the 8 in `8 Советская 28` in the street.
fn house(words: &[&str]) -> Option<(usize, usize)> {
    for (i, &word) in words.iter().enumerate() {
        if !starts_number(word) {
            continue;
        }
        let mut end = i + 1;
        if end + 1 == words.len()
            && words[end].chars().count() == 1
            && words[end].starts_with(char::is_alphabetic)
        {
            end += 1;
        }
        while end < words.len() {
            let len = part_len(&words[end..]);
            if len == 0 {
                break;
            }
            end += len;
        }
        if end == words.len()
            || (!words[end..].iter().any(|w| starts_number(w))
                && !matches!(words[end], "линия" | "линии" | "года" | "лет"))
        {
            return Some((i, end));
        }
    }
    None
}

/// Exact house, part of this house, then numeric prefix. Never turn
/// a specified part into a different number (e.g. 2к3 into 2к30).
pub(super) fn house_tier(prefix: &str, number: &str) -> Option<u8> {
    let suffix = number.strip_prefix(prefix)?;
    if suffix.is_empty() {
        Some(0)
    } else if prefix.chars().all(char::is_numeric) {
        Some(if suffix.starts_with(|c: char| c.is_ascii_digit()) {
            2
        } else {
            1
        })
    } else if suffix.starts_with(['к', 'с'])
        || suffix.starts_with("лит")
        || prefix.ends_with(['к', 'с'])
        || prefix.ends_with("лит")
    {
        Some(1)
    } else {
        None
    }
}

pub(in crate::search) fn parse<'a>(input: &'a str, cities: &HashSet<String>) -> Query<'a> {
    let mut text = input;
    let mut locality = None;
    for (i, _) in input.match_indices(' ') {
        let (left, right) = (&input[..i], &input[i + 1..]);
        for (city, rest) in [(left, right), (right, left)] {
            let city = if city == "спб" {
                "санкт-петербург"
            } else {
                city
            };
            if cities.contains(city) && city.len() > locality.map_or(0, str::len) {
                let words: Vec<_> = rest.split_whitespace().collect();
                if house(&words) == Some((0, words.len())) {
                    continue;
                }
                locality = Some(city);
                text = rest;
            }
        }
    }
    let mut words: Vec<_> = text
        .split_whitespace()
        .map(|w| w.trim_end_matches('.'))
        .collect();
    let mut number = String::new();
    if let Some((start, end)) = house(&words) {
        number = house_key(&words[start..end].join(""));
        let marker = start > 0 && matches!(words[start - 1], "д" | "дом");
        words.drain(start - usize::from(marker)..end);
        if words.first().is_some_and(|w| matches!(*w, "д" | "дом")) {
            words.remove(0);
        }
    }
    let street = words
        .into_iter()
        .map(|word| match word {
            "ул" => "улица",
            "пр" | "пр-т" | "просп" => "проспект",
            "пер" => "переулок",
            "наб" => "набережная",
            "пл" => "площадь",
            "бул" | "б-р" => "бульвар",
            "во" | "в.о" => "в о",
            _ => word,
        })
        .collect::<Vec<_>>()
        .join(" ");
    Query {
        street,
        number,
        locality,
    }
}

pub(in crate::search) fn terms(street: &str) -> Vec<&str> {
    let mut terms: Vec<&str> = Vec::new();
    for word in search_words(street) {
        if matches!(word, "я" | "й" | "ая" | "ый" | "ое" | "е")
            && terms.last().is_some_and(|w| starts_number(w))
        {
            continue;
        }
        terms.push(word);
    }
    terms
}
