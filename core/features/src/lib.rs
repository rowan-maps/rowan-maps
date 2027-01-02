//! Shared OSM feature model and place classification, independent of the renderer.

mod address;
mod category;
pub use address::house_key;
mod classify;
mod id;
pub use category::{Category, CategoryGroup};
pub use classify::classify;
pub use id::FeatureId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Apply the same normalization to imported names and search input.
pub fn search_key(name: &str) -> String {
    name.nfc()
        .collect::<String>()
        .to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Keep vowel signs and other combining marks attached to their letters.
pub fn search_words(key: &str) -> impl Iterator<Item = &str> {
    key.split(|c: char| !c.is_alphanumeric() && !is_combining_mark(c))
        .filter(|word| !word.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsmType {
    Node,
    Way,
    Relation,
}

/// OSM numbers are only unique within an element type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OsmId {
    pub osm_type: OsmType,
    pub osm_id: u64,
}

/// A point for display, not an editable representation of a way or relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub lon_e7: i32,
    pub lat_e7: i32,
}

impl Position {
    pub fn is_valid(self) -> bool {
        (-900_000_000..=900_000_000).contains(&self.lat_e7)
            && (-1_800_000_000..=1_800_000_000).contains(&self.lon_e7)
    }

    pub fn distance_m(self, other: Self) -> f64 {
        let radians = |v: i32| (f64::from(v) / 1e7).to_radians();
        let (lat1, lat2) = (radians(self.lat_e7), radians(other.lat_e7));
        let dlon = radians(other.lon_e7) - radians(self.lon_e7);
        let h = ((lat2 - lat1) * 0.5).sin().powi(2)
            + lat1.cos() * lat2.cos() * (dlon * 0.5).sin().powi(2);
        12_742_000.0 * h.sqrt().min(1.0).asin()
    }
}

/// Geometry of the source feature, not the shape of its marker on the map.
/// An OSM way can be a line or an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometryType {
    Point,
    Line,
    Area,
}

/// Original data available for inspection even without a searchable place.
#[derive(Debug)]
pub struct Feature {
    pub id: FeatureId,
    /// Some providers strip version metadata. Never infer a version for editing.
    pub osm_version: Option<u32>,
    pub geometry_type: GeometryType,
    pub tags: BTreeMap<String, String>,
}

/// A catalog entry refers to its source without duplicating its tags.
#[derive(Debug)]
pub struct Place {
    pub feature_id: FeatureId,
    pub position: Position,
    /// Primary category first. Category names are independent of map icons.
    pub categories: Vec<Category>,
}
