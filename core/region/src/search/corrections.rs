use super::categories;
use anyhow::Result;
use fst::{IntoStreamer, Set, Streamer};
use levenshtein_automata::{Distance, LevenshteinAutomatonBuilder};
use rowan_features::search_words;
use rusqlite::Connection;
use std::{collections::BTreeSet, sync::LazyLock};

const MAX_WORD: usize = 32;
const MAX_SPELLINGS: usize = 4;
static BUILDER: LazyLock<LevenshteinAutomatonBuilder> =
    LazyLock::new(|| LevenshteinAutomatonBuilder::new(1, true));

fn eligible(word: &str) -> bool {
    (4..=MAX_WORD).contains(&word.chars().count()) && word.chars().all(char::is_alphabetic)
}

pub(super) enum Vocabulary {
    Places,
    Streets,
}

fn build(db: &Connection, vocabulary: &Vocabulary) -> Result<Set<Vec<u8>>> {
    let mut words = BTreeSet::new();
    let mut insert = |name: &str| {
        words.extend(
            search_words(name)
                .filter(|word| eligible(word))
                .map(str::to_owned),
        );
    };
    let sql = match vocabulary {
        Vocabulary::Places => {
            for phrase in categories::phrases() {
                insert(phrase)
            }
            "SELECT DISTINCT key FROM search_names ORDER BY key"
        }
        Vocabulary::Streets => "SELECT key FROM street_fts",
    };
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        insert(row.get_ref(0)?.as_str()?);
    }
    Ok(Set::from_iter(words)?)
}

pub(super) fn generate(
    db: &Connection,
    dictionary: &mut Option<Set<Vec<u8>>>,
    query: &str,
    vocabulary: Vocabulary,
) -> Result<Vec<(String, i32)>> {
    // Bound the number of automata and alternative SQLite searches per keystroke.
    let terms = search_words(query).collect::<Vec<_>>();
    if terms.len() > 8 || query.chars().count() > 128 {
        return Ok(Vec::new());
    }
    let mut variants = Vec::new();
    let mut add = |text: String, penalty| {
        if text != query && !variants.iter().any(|(s, _)| s == &text) {
            variants.push((text, penalty));
        }
    };
    // Swap before tokenization: apostrophe and semicolon are Russian letters.
    add(swap_layout(query), 35);
    if query.chars().all(|c| c.is_ascii_alphabetic() || c == ' ') {
        add(
            query
                .split_whitespace()
                .map(|word| match vocabulary {
                    Vocabulary::Streets => transliterate_street(word),
                    Vocabulary::Places => transliterate(word),
                })
                .collect::<Vec<_>>()
                .join(" "),
            45,
        );
    }
    let mut candidates = BTreeSet::new();
    for (index, &term) in terms.iter().enumerate().filter(|(_, term)| eligible(term)) {
        let words = match dictionary {
            Some(words) => words,
            None => dictionary.insert(build(db, &vocabulary)?),
        };
        if terms.len() > 1
            && words
                .range()
                .ge(term)
                .into_stream()
                .next()
                .is_some_and(|w| w.starts_with(term.as_bytes()))
        {
            continue;
        }
        let length = term.chars().count();
        let mut matches = words.search(BUILDER.build_prefix_dfa(term)).into_stream();
        let mut full = None;
        while let Some(bytes) = matches.next() {
            let word = std::str::from_utf8(bytes)?;
            if word.starts_with(term) {
                continue;
            }
            let delta = length.abs_diff(word.chars().count());
            // Collapse long completions into the same corrected prefix.
            let replacement = if delta <= 1 {
                word
            } else {
                let dfa = full.get_or_insert_with(|| BUILDER.build_dfa(term));
                let Some(prefix) = [length, length + 1, length - 1]
                    .into_iter()
                    .filter_map(|n| word.char_indices().nth(n).map(|(end, _)| &word[..end]))
                    .find(|prefix| matches!(dfa.eval(prefix), Distance::Exact(_)))
                else {
                    continue;
                };
                prefix
            };
            let mut corrected = terms.clone();
            corrected[index] = replacement;
            candidates.insert((delta.min(2), corrected.join(" ")));
            if candidates.len() > MAX_SPELLINGS {
                candidates.pop_last();
            }
        }
    }
    for (_, text) in candidates {
        add(text, 65);
    }
    Ok(variants)
}

fn swap_layout(query: &str) -> String {
    const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбю";
    let (from, to) = if query.chars().any(|c| RU.contains(c)) {
        (RU, EN)
    } else {
        (EN, RU)
    };
    query
        .chars()
        .map(|c| {
            from.chars()
                .position(|key| key == c)
                .and_then(|i| to.chars().nth(i))
                .unwrap_or(c)
        })
        .collect()
}

pub(super) fn transliterate_street(word: &str) -> String {
    if let Some(base) = word.strip_suffix("sky") {
        return format!("{}ский", transliterate(base));
    }
    transliterate(word)
}

fn transliterate(mut word: &str) -> String {
    const RULES: &[(&str, &str)] = &[
        ("shch", "щ"),
        ("sh", "ш"),
        ("ch", "ч"),
        ("zh", "ж"),
        ("kh", "х"),
        ("ts", "ц"),
        ("ya", "я"),
        ("yu", "ю"),
        ("yo", "е"),
    ];
    let mut result = String::new();
    if word.starts_with("herm") {
        word = &word[1..];
    }
    while !word.is_empty() {
        if let Some(&(latin, russian)) = RULES.iter().find(|(latin, _)| word.starts_with(latin)) {
            result.push_str(russian);
            word = &word[latin.len()..];
        } else {
            // Only lowercase ASCII enters this converter. Match ya/yu/yo
            // before treating y after a vowel as й (e.g. -aya vs -ay).
            let letter = word.as_bytes()[0] as char;
            let mapped = match letter {
                'e' if result.is_empty() => 'э',
                'y' if result.ends_with(['а', 'е', 'и', 'о', 'у', 'ы', 'э', 'ю', 'я']) => {
                    'й'
                }
                'x' => {
                    result.push('к');
                    'с'
                }
                _ => "абцдефгхийклмнопкрстуввхыз"
                    .chars()
                    .nth(letter as usize - 'a' as usize)
                    .unwrap_or(letter),
            };
            result.push(mapped);
            word = &word[1..];
        }
    }
    result
}
