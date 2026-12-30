use crate::import;
use anyhow::Result;
use rowan_features::{Category, GeometryType, OsmId, Position};
use std::{collections::BTreeMap, io::Write, path::Path};

// Keep the debug JSONL format independent of the in-memory model.
#[derive(serde::Serialize)]
struct ExportRow<'a> {
    #[serde(flatten)]
    source: OsmId,
    osm_version: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    geometry_type: Option<GeometryType>,
    #[serde(flatten)]
    position: Option<Position>,
    categories: &'a [Category],
    tags: &'a BTreeMap<String, String>,
}

pub fn write(input: &Path, out: &mut impl Write, all_features: bool) -> Result<()> {
    let mut write = |row: ExportRow<'_>| -> Result<()> {
        serde_json::to_writer(&mut *out, &row)?;
        writeln!(out)?;
        Ok(())
    };
    if all_features {
        import::features(input, |item, position| {
            write(ExportRow {
                source: item.feature.id.osm(),
                osm_version: item.feature.osm_version,
                geometry_type: Some(item.feature.geometry_type),
                position,
                categories: &item.categories,
                tags: &item.feature.tags,
            })
        })?;
    } else {
        import::places(input, |feature, place| {
            write(ExportRow {
                source: feature.id.osm(),
                osm_version: feature.osm_version,
                geometry_type: None,
                position: Some(place.position),
                categories: &place.categories,
                tags: &feature.tags,
            })
        })?;
    }
    Ok(())
}
