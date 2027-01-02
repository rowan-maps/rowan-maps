//! Mobile bindings for the offline region reader.

mod card;
mod navigation;
mod routing;
mod user;
pub use card::*;
pub use navigation::*;
pub use routing::*;
use rowan_features::{Category, FeatureId, GeometryType, OsmId, OsmType, Position};
use rowan_region::{
    Region,
    format::{ROUTING, category_name},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
pub use user::*;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum RegionError {
    #[error("Cannot open region: {reason}")]
    Open { reason: String },
    #[error("Invalid Rowan feature ID")]
    InvalidId,
    #[error("Cannot read feature: {reason}")]
    Lookup { reason: String },
    #[error("Cannot search region: {reason}")]
    Search { reason: String },
}

#[derive(Clone, uniffi::Record)]
pub struct RegionInfo {
    pub region_id: String,
    pub build_id: String,
    pub has_routing: bool,
    pub osm_timestamp: Option<i64>,
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ElementType {
    Node,
    Way,
    Relation,
}

/// Basemap tiles carry an unmodified OSM number, unlike packed place IDs.
#[uniffi::export]
pub fn osm_feature_id(kind: ElementType, id: i64) -> Option<i64> {
    let osm_type = match kind {
        ElementType::Node => OsmType::Node,
        ElementType::Way => OsmType::Way,
        ElementType::Relation => OsmType::Relation,
    };
    FeatureId::from_osm(OsmId {
        osm_type,
        osm_id: id.try_into().ok()?,
    })
    .map(FeatureId::raw)
}

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Geometry {
    Point,
    Line,
    Area,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Coordinates {
    pub lon_e7: i32,
    pub lat_e7: i32,
}

impl From<Coordinates> for Position {
    fn from(point: Coordinates) -> Self {
        Self {
            lon_e7: point.lon_e7,
            lat_e7: point.lat_e7,
        }
    }
}

impl From<Position> for Coordinates {
    fn from(position: Position) -> Self {
        Self {
            lon_e7: position.lon_e7,
            lat_e7: position.lat_e7,
        }
    }
}

#[derive(uniffi::Record)]
pub struct SearchArea {
    pub south_west: Coordinates,
    pub north_east: Coordinates,
    pub columns: u8,
    pub rows: u8,
}

#[derive(uniffi::Record)]
pub struct AddressInfo {
    pub street: String,
    pub number: Option<String>,
    pub locality: Option<String>,
}

#[derive(uniffi::Record)]
pub struct SearchResult {
    pub feature_id: i64,
    pub name: Option<String>,
    pub matched_key: String,
    pub category: String,
    pub position: Coordinates,
    pub distance_m: u32,
    pub address: Option<AddressInfo>,
}

impl From<rowan_region::AddressHit> for SearchResult {
    fn from(hit: rowan_region::AddressHit) -> Self {
        let title = match &hit.number {
            Some(number) => format!("{}, {number}", hit.street),
            None => hit.street.clone(),
        };
        Self {
            feature_id: hit.feature_id.raw(),
            matched_key: rowan_features::search_key(&title),
            name: Some(title),
            category: if hit.number.is_some() {
                "address"
            } else {
                "street"
            }
            .into(),
            position: hit.position.into(),
            distance_m: hit.distance_m,
            address: Some(AddressInfo {
                street: hit.street,
                number: hit.number,
                locality: hit.locality,
            }),
        }
    }
}

#[derive(uniffi::Record)]
pub struct PlaceInfo {
    pub position: Coordinates,
    pub categories: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct FeatureInfo {
    pub feature_id: i64,
    pub osm_id: i64,
    pub osm_type: ElementType,
    pub osm_version: Option<u32>,
    pub geometry_type: Geometry,
    pub position: Option<Coordinates>,
    pub tags: HashMap<String, String>,
    pub card: CardInfo,
    pub categories: Vec<String>,
    pub place: Option<PlaceInfo>,
}

fn names(categories: Vec<Category>) -> Result<Vec<String>, RegionError> {
    categories
        .into_iter()
        .map(|category| {
            category_name(category).map_err(|error| RegionError::Lookup {
                reason: error.to_string(),
            })
        })
        .collect()
}

/// One handle per installed region. Run open and lookup on a worker thread.
#[derive(uniffi::Object)]
pub struct NativeRegion {
    info: RegionInfo,
    reader: Mutex<Region>,
}

#[uniffi::export]
impl NativeRegion {
    #[uniffi::constructor]
    pub fn open(directory: String) -> Result<Arc<Self>, RegionError> {
        let reader = Region::open(directory).map_err(|error| RegionError::Open {
            reason: format!("{error:#}"),
        })?;
        let manifest = reader.manifest();
        let [west, south, east, north] = manifest.bounds;
        let info = RegionInfo {
            region_id: manifest.region_id.clone(),
            build_id: manifest.build_id.clone(),
            has_routing: manifest.files.contains_key(ROUTING),
            osm_timestamp: manifest.osm_timestamp,
            west,
            south,
            east,
            north,
        };
        Ok(Arc::new(Self {
            info,
            reader: Mutex::new(reader),
        }))
    }

    pub fn info(&self) -> RegionInfo {
        self.info.clone()
    }

    /// Search from the map center on a worker thread. Passing no user handle
    /// gives the same results as a profile with personalization disabled.
    pub fn search(
        &self,
        query: String,
        center: Coordinates,
        limit: u32,
        user: Option<Arc<NativeUserData>>,
        area: Option<SearchArea>,
    ) -> Result<Vec<SearchResult>, RegionError> {
        let profile = user
            .as_ref()
            .map(|data| data.search_profile())
            .transpose()
            .map_err(|error| RegionError::Search {
                reason: error.to_string(),
            })?
            .unwrap_or_default();
        let center = Position::from(center);
        let bounds = area.map(|area| rowan_region::SearchBounds {
            west: area.south_west.lon_e7,
            south: area.south_west.lat_e7,
            east: area.north_east.lon_e7,
            north: area.north_east.lat_e7,
            columns: area.columns,
            rows: area.rows,
        });
        let mut reader = self.reader.lock().map_err(|_| RegionError::Search {
            reason: "reader unavailable".into(),
        })?;
        let hits = reader
            .search_in_bounds(&query, center, limit as usize, &profile, bounds)
            .map_err(|error| RegionError::Search {
                reason: format!("{error:#}"),
            })?;
        let mut addresses = if Region::is_category_query(&query) {
            Vec::new()
        } else {
            reader
                .search_addresses_in_bounds(&query, center, limit as usize, bounds)
                .map_err(|error| RegionError::Search {
                    reason: format!("{error:#}"),
                })?
        };
        drop(reader);
        // Keep places reachable above the keyboard for ambiguous street prefixes.
        if !hits.is_empty() && addresses.iter().all(|a| a.number.is_none()) {
            addresses.truncate(3);
        }
        let mut seen = std::collections::HashSet::new();
        let mut results: Vec<_> = addresses
            .into_iter()
            .filter(|a| seen.insert(a.feature_id))
            .map(SearchResult::from)
            .collect();
        let places = hits
            .into_iter()
            .filter(|hit| seen.insert(hit.feature_id))
            .take(limit as usize - results.len())
            .map(|hit| {
                Ok(SearchResult {
                    feature_id: hit.feature_id.raw(),
                    name: hit.name,
                    matched_key: hit.matched_key,
                    category: category_name(hit.category).map_err(|error| RegionError::Search {
                        reason: error.to_string(),
                    })?,
                    position: hit.position.into(),
                    distance_m: hit.distance_m,
                    address: None,
                })
            })
            .collect::<Result<Vec<_>, RegionError>>()?;
        results.extend(places);
        Ok(results)
    }

    pub fn saved_address(&self, feature_id: i64) -> Result<Option<SearchResult>, RegionError> {
        let id = FeatureId::from_raw(feature_id).ok_or(RegionError::InvalidId)?;
        self.reader
            .lock()
            .map_err(|_| RegionError::Lookup {
                reason: "reader unavailable".into(),
            })?
            .saved_address(id)
            .map(|hit| hit.map(Into::into))
            .map_err(|error| RegionError::Lookup {
                reason: format!("{error:#}"),
            })
    }

    /// Accept the packed ID from a places tile. Missing objects return null.
    pub fn lookup(&self, feature_id: i64) -> Result<Option<FeatureInfo>, RegionError> {
        let id = FeatureId::from_raw(feature_id).ok_or(RegionError::InvalidId)?;
        let mut reader = self.reader.lock().map_err(|_| RegionError::Lookup {
            reason: "reader unavailable".into(),
        })?;
        let details = reader.lookup(id).map_err(|error| RegionError::Lookup {
            reason: format!("{error:#}"),
        })?;
        let Some(details) = details else {
            return Ok(None);
        };
        let building_address =
            if details.place.is_some() && !details.feature.tags.contains_key("addr:street") {
                reader
                    .building_address(id)
                    .map_err(|error| RegionError::Lookup {
                        reason: format!("{error:#}"),
                    })?
            } else {
                None
            };
        drop(reader);
        let source = id.osm();
        let mut card = describe(&details.feature.tags);
        if card.address.is_none() {
            card.building_address = building_address;
        }
        if card.hours.is_some() && card.timezone.is_none() {
            card.timezone = details
                .position
                .or_else(|| details.place.as_ref().map(|p| p.position))
                .and_then(local_timezone);
        }
        let place = match details.place {
            Some(p) => Some(PlaceInfo {
                position: p.position.into(),
                categories: names(p.categories)?,
            }),
            None => None,
        };
        Ok(Some(FeatureInfo {
            feature_id,
            osm_id: source.osm_id as i64,
            osm_type: match source.osm_type {
                OsmType::Node => ElementType::Node,
                OsmType::Way => ElementType::Way,
                OsmType::Relation => ElementType::Relation,
            },
            osm_version: details.feature.osm_version,
            geometry_type: match details.feature.geometry_type {
                GeometryType::Point => Geometry::Point,
                GeometryType::Line => Geometry::Line,
                GeometryType::Area => Geometry::Area,
            },
            position: details.position.map(Into::into),
            card,
            tags: details.feature.tags.into_iter().collect(),
            categories: names(details.categories)?,
            place,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basemap_ids_keep_the_type_and_full_precision() {
        let id = 10_000_000_001;
        assert_eq!(osm_feature_id(ElementType::Node, id), Some(40_000_000_004));
        assert_eq!(osm_feature_id(ElementType::Way, id), Some(40_000_000_005));
        assert_eq!(
            osm_feature_id(ElementType::Relation, id),
            Some(40_000_000_006)
        );
        assert_eq!(osm_feature_id(ElementType::Way, -1), None);
        assert_eq!(osm_feature_id(ElementType::Node, 1 << 51), None);
    }
}
