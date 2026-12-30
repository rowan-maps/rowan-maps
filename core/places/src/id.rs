use crate::{OsmId, OsmType};

/// Shared by the SQLite primary key and MVT feature ID. Keep the integer
/// exactly representable in JavaScript as well as in SQLite.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct PlaceId(i64);

impl PlaceId {
    pub fn from_osm(source: OsmId) -> Option<Self> {
        let kind = match source.osm_type {
            OsmType::Node => 0,
            OsmType::Way => 1,
            OsmType::Relation => 2,
        };
        (1..(1u64 << 51))
            .contains(&source.osm_id)
            .then_some(Self(((source.osm_id << 2) | kind) as i64))
    }

    pub fn from_raw(value: i64) -> Option<Self> {
        ((4..(1i64 << 53)).contains(&value) && value & 3 != 3).then_some(Self(value))
    }

    pub fn raw(self) -> i64 {
        self.0
    }

    pub fn osm(self) -> OsmId {
        let osm_type = match self.0 & 3 {
            0 => OsmType::Node,
            1 => OsmType::Way,
            2 => OsmType::Relation,
            _ => unreachable!("reserved type cannot be constructed"),
        };
        OsmId {
            osm_type,
            osm_id: (self.0 >> 2) as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_ids_are_reversible_and_safe_for_the_preview() {
        for osm_type in [OsmType::Node, OsmType::Way, OsmType::Relation] {
            for osm_id in [1, 5_040_165_419, (1 << 51) - 1] {
                let source = OsmId { osm_type, osm_id };
                let value = PlaceId::from_osm(source).unwrap().raw();
                assert_eq!(PlaceId::from_raw(value).unwrap().osm(), source);
            }
            for osm_id in [0, 1 << 51, u64::MAX] {
                assert!(PlaceId::from_osm(OsmId { osm_type, osm_id }).is_none());
            }
        }
        for value in [-1, 0, 2, 7, 1 << 53] {
            assert!(PlaceId::from_raw(value).is_none());
        }
    }
}
