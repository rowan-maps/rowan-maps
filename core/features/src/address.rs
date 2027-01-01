use crate::search_key;

/// Keep separators that distinguish a range or a corner address. Only
/// expand designators before a value: the Р in `литР` is itself a letter.
pub fn house_key(number: &str) -> String {
    let compact: String = search_key(number)
        .replace(['–', '—'], "-")
        .chars()
        .filter(|c| !matches!(c, ' ' | '.' | ',' | '"' | '«' | '»'))
        .collect();
    let mut rest = compact.as_str();
    let mut key = String::new();
    while let Some(c) = rest.chars().next() {
        let part = [
            ("корпус", "к"),
            ("корп", "к"),
            ("строение", "с"),
            ("стр", "с"),
            ("литера", "лит"),
            ("литер", "лит"),
        ]
        .into_iter()
        .find_map(|(word, short)| {
            let tail = rest.strip_prefix(word)?;
            let next = tail.chars().next()?;
            (if short == "лит" {
                next.is_alphabetic()
            } else {
                next.is_ascii_digit()
            })
            .then_some((short, tail))
        });
        if let Some((short, tail)) = part {
            key.push_str(short);
            rest = tail;
        } else {
            key.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    key
}

#[test]
fn house_parts_preserve_distinctions() {
    assert_eq!(house_key("2 корп. 3 стр. 1"), "2к3с1");
    assert_eq!(house_key("2 корпус 3 строение 1"), "2к3с1");
    assert_eq!(house_key("2 к2 литера Щ"), "2к2литщ");
    assert_eq!(house_key("10 литР"), "10литр");
    assert_eq!(house_key("10А"), "10а");
    assert_eq!(house_key("10 литА"), "10лита");
    assert_eq!(house_key("13–15/52 литБД"), "13-15/52литбд");
}
