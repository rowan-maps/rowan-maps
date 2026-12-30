//! Shared offline place model.

mod id;
pub use id::PlaceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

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

#[derive(Debug, Serialize, Deserialize)]
pub struct Place {
    #[serde(flatten)]
    pub source: OsmId,
    /// Some providers strip version metadata. Never infer a version for editing.
    pub osm_version: Option<u32>,
    #[serde(flatten)]
    pub position: Position,
    /// Primary category first. Category names are independent of map icons.
    pub categories: Vec<Category>,
    pub tags: BTreeMap<String, String>,
}

// Declaration order is classification priority, not the on-disk ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    SubwayStation,
    RailwayStation,
    RailwayHalt,
    BusStation,
    BusStop,
    TramStop,
    FerryTerminal,
    Museum,
    Theatre,
    Cinema,
    ArtsCentre,
    Castle,
    Monument,
    Viewpoint,
    Attraction,
    Hospital,
    Clinic,
    Doctors,
    Dentist,
    Pharmacy,
    Bakery,
    Cafe,
    Restaurant,
    FastFood,
    Bar,
    Pub,
    Supermarket,
    ConvenienceStore,
    PickupPoint,
    Hotel,
    Hostel,
    GuestHouse,
    Park,
    Garden,
    Stadium,
    SportsCentre,
    SwimmingPool,
    Playground,
    Pitch,
    PostOffice,
    Bank,
    Atm,
    Toilets,
}
