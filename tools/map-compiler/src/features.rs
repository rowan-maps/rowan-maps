use anyhow::{Context, Result};
use osmpbf::Element;
use rowan_features::{
    Category, Feature, FeatureId, GeometryType, OsmId, OsmType, Position, classify,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Places,
    Catalog,
    AllFeatures,
}

pub struct Candidate {
    pub feature: Feature,
    pub categories: Vec<Category>,
}

impl Candidate {
    pub fn read(element: &Element<'_>, scope: Scope) -> Result<Option<Self>> {
        use GeometryType::{Area, Line, Point};
        match element {
            Element::Node(n) => Self::new(
                scope,
                OsmType::Node,
                Point,
                n.id(),
                n.info().version(),
                n.tags(),
            ),
            Element::DenseNode(n) => Self::new(
                scope,
                OsmType::Node,
                Point,
                n.id(),
                n.info().map(|i| i.version()),
                n.tags(),
            ),
            Element::Way(w) => {
                let Some(mut item) = Self::new(
                    scope,
                    OsmType::Way,
                    Line,
                    w.id(),
                    w.info().version(),
                    w.tags(),
                )?
                else {
                    return Ok(None);
                };
                let mut refs = w.refs();
                let first = refs.next();
                if refs.len() >= 3 && first == refs.last() && item.is_area() {
                    item.feature.geometry_type = Area;
                }
                Ok(Some(item))
            }
            Element::Relation(r) => {
                if !r
                    .tags()
                    .any(|(k, v)| k == "type" && matches!(v, "multipolygon" | "boundary"))
                {
                    return Ok(None);
                }
                Self::new(
                    scope,
                    OsmType::Relation,
                    Area,
                    r.id(),
                    r.info().version(),
                    r.tags(),
                )
            }
        }
    }

    fn new<'a>(
        scope: Scope,
        osm_type: OsmType,
        geometry_type: GeometryType,
        id: i64,
        version: Option<i32>,
        tags: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    ) -> Result<Option<Self>> {
        if id <= 0 || tags.clone().next().is_none() {
            return Ok(None);
        }
        let mut categories = classify(tags.clone());
        if scope != Scope::AllFeatures {
            let building = categories.contains(&Category::Building);
            categories.retain(|c| c.is_place());
            // Named buildings are searchable even without a POI. Never
            // replace or duplicate an existing destination such as a museum.
            if categories.is_empty()
                && building
                && tags.clone().any(|(key, value)| {
                    crate::sqlite::is_building_name(key)
                        && value.split(';').any(|name| !name.trim().is_empty())
                })
            {
                categories.push(Category::Building);
            }
            if categories.is_empty() {
                let has = |key| tags.clone().any(|(k, v)| k == key && !v.trim().is_empty());
                if scope == Scope::Places
                    || !(has("addr:housenumber") && (has("addr:street") || has("addr:place"))
                        || osm_type == OsmType::Way && has("highway") && has("name"))
                {
                    return Ok(None);
                }
            }
        }
        let source = OsmId {
            osm_type,
            osm_id: id as u64,
        };
        Ok(Some(Self {
            feature: Feature {
                id: FeatureId::from_osm(source)
                    .with_context(|| format!("OSM ID outside the supported range: {source:?}"))?,
                osm_version: version.filter(|&v| v > 0).map(|v| v as u32),
                geometry_type,
                tags: tags.map(|(k, v)| (k.to_owned(), v.to_owned())).collect(),
            },
            categories,
        }))
    }

    // Closed ways may be linear (a roundabout or a fence). Honor explicit
    // area tags before inferring the shape from common polygon conventions.
    fn is_area(&self) -> bool {
        let tags = &self.feature.tags;
        match tags.get("area").map(String::as_str) {
            Some("no") => false,
            Some("yes") => true,
            _ => {
                // Address-only candidates have no place categories. Use
                // their original classification just as the feature pass does.
                let original;
                let categories = if self.categories.is_empty() {
                    original = classify(tags);
                    &original
                } else {
                    &self.categories
                };
                categories
                    .iter()
                    .any(|c| c.is_place() || matches!(c, Category::Building | Category::WaterBody))
                    || [
                        "area:highway",
                        "landuse",
                        "building:part",
                        "shop",
                        "leisure",
                        "tourism",
                    ]
                    .iter()
                    .any(|&key| tags.get(key).is_some_and(|v| v != "no"))
                    || matches!(
                        tags.get("natural").map(String::as_str),
                        Some("wood" | "grassland" | "scrub" | "wetland" | "beach" | "heath")
                    )
            }
        }
    }
}

pub fn node_position(element: &Element<'_>) -> Option<(i64, Position)> {
    let (id, lon_e7, lat_e7) = match element {
        Element::Node(n) => (n.id(), n.decimicro_lon(), n.decimicro_lat()),
        Element::DenseNode(n) => (n.id(), n.decimicro_lon(), n.decimicro_lat()),
        _ => return None,
    };
    Some((id, Position { lon_e7, lat_e7 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_buildings_are_fallback_destinations() -> Result<()> {
        let candidate = |tags: &[(&str, &str)]| {
            Candidate::new(
                Scope::Places,
                OsmType::Relation,
                GeometryType::Area,
                7_360_389,
                Some(1),
                tags.iter().copied(),
            )
        };
        let building = ("building", "commercial");
        for key in [
            "name",
            "name:ru",
            "alt_name",
            "building:name",
            "addr:housename",
        ] {
            let item = candidate(&[building, (key, "Бизнес-центр «Бенуа»")])?.unwrap();
            assert_eq!(item.categories, [Category::Building]);
        }
        for tag in [
            ("addr:housenumber", "2"),
            ("operator", "Компания"),
            ("name:signed", "yes"),
            ("name", "  "),
        ] {
            assert!(candidate(&[building, tag])?.is_none());
        }
        let cafe = candidate(&[building, ("name", "Север"), ("amenity", "cafe")])?.unwrap();
        assert_eq!(cafe.categories, [Category::Cafe]);
        Ok(())
    }
}
