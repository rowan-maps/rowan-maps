use chrono::{Days, NaiveDate};
use opening_hours::{OpeningHours, RuleKind};
use rowan_region::format::Tags;
use std::sync::LazyLock;

pub(crate) fn local_timezone(point: rowan_features::Position) -> Option<String> {
    static ZONES: LazyLock<Option<utz::Finder>> = LazyLock::new(|| utz::Finder::new().ok());
    ZONES
        .as_ref()?
        .lookup(utz::Position {
            lon: f64::from(point.lon_e7) / 1e7,
            lat: f64::from(point.lat_e7) / 1e7,
        })
        .ok()?
        .map(str::to_owned)
}

/// Card fields are language-independent. The original, unmodified tags
/// remain available on FeatureInfo for inspection.
#[derive(uniffi::Record)]
pub struct CardInfo {
    pub address: Option<String>,
    pub building_address: Option<String>,
    pub city: Option<String>,
    pub phones: Vec<String>,
    pub website: Option<String>,
    pub email: Option<String>,
    pub hours: Option<String>,
    pub timezone: Option<String>,
    pub facts: Vec<Fact>,
}

#[derive(uniffi::Record)]
pub struct Fact {
    pub kind: FactKind,
    pub value: String,
}

#[derive(PartialEq, Eq, Debug, uniffi::Enum)]
pub enum FactKind {
    Cuisine,
    Level,
    Wifi,
    Terrace,
    Takeaway,
    Wheelchair,
    Fee,
    Brand,
    Building,
    Storeys,
    Built,
    BuildingMaterial,
    Postcode,
    Speed,
    Lanes,
    Surface,
    Oneway,
    Lit,
    Material,
    Seats,
    Backrest,
    Armrest,
}

pub(crate) fn describe(tags: &Tags) -> CardInfo {
    use FactKind::*;
    let get = |key: &str| tags.get(key).map(|s| s.trim()).filter(|s| !s.is_empty());
    let first = |key: &str, other: &str| get(key).or_else(|| get(other));
    let street = first("addr:street", "addr:place");
    let address =
        get("addr:full")
            .map(String::from)
            .or_else(|| match (street, get("addr:housenumber")) {
                (Some(street), Some(number)) => Some(format!("{street}, {number}")),
                (Some(street), None) => Some(street.into()),
                _ => None,
            });
    let mut facts = Vec::new();
    for (kind, key) in [
        (Cuisine, "cuisine"),
        (Level, "level"),
        (Wifi, "internet_access"),
        (Terrace, "outdoor_seating"),
        (Takeaway, "takeaway"),
        (Wheelchair, "wheelchair"),
        (Fee, "fee"),
        (Brand, "brand"),
        (Building, "building"),
        (Storeys, "building:levels"),
        (Built, "start_date"),
        (BuildingMaterial, "building:material"),
        (Postcode, "addr:postcode"),
        (Speed, "maxspeed"),
        (Lanes, "lanes"),
        (Surface, "surface"),
        (Oneway, "oneway"),
        (Lit, "lit"),
        (Material, "material"),
        (Seats, "seats"),
        (Backrest, "backrest"),
        (Armrest, "armrest"),
    ] {
        // The visitor-facing floor can differ from the zero-based OSM level.
        let value = if kind == Level {
            first("addr:floor", "level:ref").or_else(|| get(key))
        } else {
            get(key)
        };
        let Some(value) = value else { continue };
        if (kind == Building && value == "yes")
            || (kind == Brand && Some(value) == get("name"))
            || (kind == Wifi && value != "wlan")
        {
            continue;
        }
        facts.push(Fact {
            kind,
            value: value.to_owned(),
        });
    }
    CardInfo {
        address,
        building_address: None,
        city: first("addr:city", "addr:town").map(String::from),
        phones: first("contact:phone", "phone")
            .into_iter()
            .flat_map(|s| s.split(';'))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        email: first("contact:email", "email").map(String::from),
        website: first("contact:website", "website").map(String::from),
        hours: get("opening_hours").map(String::from),
        timezone: get("timezone").map(String::from),
        facts,
    }
}

#[derive(uniffi::Record)]
pub struct OpenInterval {
    /// Minutes from midnight, with an exclusive upper bound (1440 = 24:00).
    pub start: i32,
    pub end: i32,
}

/// Seven local calendar days. Empty output means show the original expression
/// instead of guessing about holidays, solar times or conditional hours.
#[uniffi::export]
pub fn opening_week(expression: String, first_day: i32) -> Vec<Vec<OpenInterval>> {
    if expression.len() > 1024
        || expression.contains(['"', '+', '|'])
        || expression
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|word| {
                !matches!(
                    word,
                    "" | "Mo" | "Tu" | "We" | "Th" | "Fr" | "Sa" | "Su" | "off" | "open" | "closed"
                )
            })
    {
        return vec![];
    }
    let Some(first) = NaiveDate::from_epoch_days(first_day) else {
        return vec![];
    };
    let Ok(schedule) = OpeningHours::parse(&expression) else {
        return vec![];
    };
    let mut week = Vec::new();
    for day in 0..7 {
        let Some(date) = first.checked_add_days(Days::new(day)) else {
            return vec![];
        };
        let mut intervals = Vec::new();
        for period in schedule.schedule_at(date) {
            match period.kind {
                RuleKind::Open => intervals.push(OpenInterval {
                    start: period.range.start.mins_from_midnight().into(),
                    end: period.range.end.mins_from_midnight().into(),
                }),
                RuleKind::Closed => (),
                RuleKind::Unknown => return vec![],
            }
        }
        week.push(intervals);
    }
    week
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_local_time_at_the_object_not_the_device() {
        let position = rowan_features::Position {
            lon_e7: 303374018,
            lat_e7: 599358316,
        };
        assert_eq!(local_timezone(position).as_deref(), Some("Europe/Moscow"));
    }

    #[test]
    fn contacts_and_address_are_derived_only_from_present_tags() {
        let tags = Tags::from([
            ("contact:phone".into(), " +7 123 ; ; +7 456 ".into()),
            ("website".into(), " ".into()),
            ("contact:website".into(), "https://example.org".into()),
            ("addr:street".into(), "Невский проспект".into()),
            ("addr:housenumber".into(), "44".into()),
            ("building:levels".into(), "7".into()),
        ]);
        let card = describe(&tags);
        assert_eq!(card.phones, ["+7 123", "+7 456"]);
        assert_eq!(card.website.as_deref(), Some("https://example.org"));
        assert_eq!(card.address.as_deref(), Some("Невский проспект, 44"));
        assert_eq!(card.facts[0].kind, FactKind::Storeys);
        assert!(describe(&Tags::new()).address.is_none());
    }

    #[test]
    fn prefer_display_floor_over_the_map_level() {
        let floor = |tags: &Tags| {
            describe(tags)
                .facts
                .into_iter()
                .find(|f| f.kind == FactKind::Level)
                .map(|f| f.value)
        };
        let mut tags = Tags::from([
            ("level".into(), "0".into()),
            ("addr:floor".into(), "1".into()),
        ]);
        assert_eq!(floor(&tags).as_deref(), Some("1"));
        tags.remove("level");
        assert_eq!(floor(&tags).as_deref(), Some("1"));
        tags.remove("addr:floor");
        tags.insert("level".into(), "-1".into());
        assert_eq!(floor(&tags).as_deref(), Some("-1"));
        tags.insert("level:ref".into(), "B1".into());
        assert_eq!(floor(&tags).as_deref(), Some("B1"));
    }

    #[test]
    fn preserve_explicit_negatives_and_conditional_speed_codes() {
        let tags = Tags::from([
            ("backrest".into(), "no".into()),
            ("maxspeed".into(), "RU:urban".into()),
        ]);
        let card = describe(&tags);
        assert!(
            card.facts
                .iter()
                .any(|f| f.kind == FactKind::Backrest && f.value == "no")
        );
        assert!(
            card.facts
                .iter()
                .any(|f| f.kind == FactKind::Speed && f.value == "RU:urban")
        );
    }

    #[test]
    fn schedule_follows_weekdays_and_overnight_intervals() {
        // 2024-01-01 was a Monday.
        let week = opening_week("Mo-Fr 10:00-18:30; Sa 11:00-18:30; Su off".into(), 19723);
        assert_eq!(week[0][0].start, 600);
        assert_eq!(week[5][0].start, 660);
        assert!(week[6].is_empty());
        let daily = opening_week("11:00-05:00".into(), 19723);
        assert_eq!(daily[0][0].end, 300);
        assert_eq!(daily[0][1].start, 660);
        assert_eq!(opening_week("24/7".into(), 19723)[6][0].end, 1440);
        assert!(opening_week("Mo-Fr 10:00-16:00; PH off".into(), 19723).is_empty());
        assert!(opening_week("not a schedule".into(), 19723).is_empty());
    }
}
