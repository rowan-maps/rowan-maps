use crate::features::{Candidate, Scope, node_position};
use crate::geometry::{Nodes, Ways, in_bounds, line_position, resolve_area};
use anyhow::{Result, ensure};
use geo::MultiPolygon;
use osmpbf::{BlobDecode, BlobReader, Element, HeaderBBox, RelMemberType};
use rowan_features::{Feature, GeometryType, Place, Position};
use std::path::Path;

impl Candidate {
    pub fn emit(
        self,
        position: Position,
        emit: &mut impl FnMut(&Feature, &Place) -> Result<()>,
    ) -> Result<()> {
        let place = Place {
            feature_id: self.feature.id,
            position,
            categories: self.categories,
        };
        emit(&self.feature, &place)
    }
}

pub fn features(
    input: &Path,
    mut emit: impl FnMut(&Candidate, Option<Position>) -> Result<()>,
) -> Result<()> {
    scan(input, |element| {
        if let Some(item) = Candidate::read(&element, Scope::AllFeatures)? {
            emit(&item, node_position(&element).map(|(_, position)| position))?;
        }
        Ok(())
    })?;
    Ok(())
}

struct Area {
    place: Candidate,
    outer: Vec<i64>,
    inner: Vec<i64>,
}

impl Area {
    fn resolve(&self, ways: &Ways, nodes: &Nodes) -> Result<(Position, MultiPolygon)> {
        let parts = |ids: &[i64]| ids.iter().map(|id| ways[id].as_slice()).collect();
        resolve_area(parts(&self.outer), parts(&self.inner), nodes)
    }
}

fn scan(
    path: &Path,
    mut visit: impl FnMut(Element<'_>) -> Result<()>,
) -> Result<(Option<HeaderBBox>, Option<i64>)> {
    let mut header = false;
    let mut bounds = None;
    let mut timestamp = None;
    for blob in BlobReader::from_path(path)? {
        match blob?.decode()? {
            BlobDecode::OsmHeader(block) => {
                bounds = block.bbox();
                timestamp = block.osmosis_replication_timestamp();
                for feature in block.required_features() {
                    ensure!(
                        matches!(
                            feature.as_str(),
                            "OsmSchema-V0.6" | "DenseNodes" | "LocationsOnWays"
                        ),
                        "unsupported PBF feature: {feature}"
                    );
                }
                header = true;
            }
            BlobDecode::OsmData(block) => {
                ensure!(header, "missing OSM header");
                for element in block.elements() {
                    visit(element)?;
                }
            }
            BlobDecode::Unknown(_) => {}
        }
    }
    ensure!(header, "missing OSM header");
    Ok((bounds, timestamp))
}

pub fn places(
    input: &Path,
    mut emit: impl FnMut(&Feature, &Place) -> Result<()>,
) -> Result<Option<i64>> {
    positioned(input, Scope::Places, |item, position, _| {
        item.emit(position, &mut emit)
    })
}

pub fn positioned(
    input: &Path,
    scope: Scope,
    mut emit: impl FnMut(Candidate, Position, Option<&MultiPolygon>) -> Result<()>,
) -> Result<Option<i64>> {
    // Scan dependencies in reverse order so we only retain nodes needed for catalog geometry.
    let mut areas = Vec::new();
    let mut ways = Ways::new();
    let mut skipped = 0;
    let mut outside = 0;
    let (bounds, timestamp) = scan(input, |element| {
        let Element::Relation(ref r) = element else {
            return Ok(());
        };
        let Some(place) = Candidate::read(&element, scope)? else {
            return Ok(());
        };
        let mut area = Area {
            place,
            outer: vec![],
            inner: vec![],
        };
        for member in r.members() {
            let parts = match member.role()? {
                "outer" | "" => &mut area.outer,
                "inner" => &mut area.inner,
                _ => continue,
            };
            if member.member_type != RelMemberType::Way {
                eprintln!(
                    "Skipping relation/{}: non-way ring member {}",
                    r.id(),
                    member.member_id
                );
                skipped += 1;
                return Ok(());
            }
            parts.push(member.member_id);
            ways.entry(member.member_id).or_default();
        }
        areas.push(area);
        Ok(())
    })?;
    let mut nodes = Nodes::new();
    let mut lines = Vec::new();
    scan(input, |element| {
        let Element::Way(ref w) = element else {
            return Ok(());
        };
        match Candidate::read(&element, scope)? {
            Some(place) if place.feature.geometry_type == GeometryType::Area => {
                areas.push(Area {
                    place,
                    outer: vec![w.id()],
                    inner: vec![],
                });
            }
            Some(place)
                if scope == Scope::Catalog
                    && crate::sqlite::street_name(&place.feature.tags).is_some() =>
            {
                lines.push((w.id(), place));
            }
            _ if ways.contains_key(&w.id()) => (),
            _ => return Ok(()),
        }
        let refs: Vec<_> = w.refs().collect();
        for &id in &refs {
            nodes.entry(id).or_default();
        }
        ways.insert(w.id(), refs);
        Ok(())
    })?;
    let mut count = 0;
    scan(input, |element| {
        let Some((id, position)) = node_position(&element) else {
            return Ok(());
        };
        if let Some(slot) = nodes.get_mut(&id) {
            *slot = Some(position);
        }
        if let Some(place) = Candidate::read(&element, scope)? {
            if !in_bounds(position, bounds.as_ref()) {
                outside += 1;
                return Ok(());
            }
            emit(place, position, None)?;
            count += 1;
        }
        Ok(())
    })?;
    let mut area_count = 0;
    if scope == Scope::Catalog {
        // Index tenant anchors before visiting numbered buildings. Borrow
        // each resolved polygon once instead of retaining a region's geometry.
        areas.sort_by_key(|area| {
            area.place
                .feature
                .tags
                .get("addr:housenumber")
                .is_some_and(|n| !n.trim().is_empty())
        });
    }
    for area in areas {
        match area.resolve(&ways, &nodes) {
            Ok((position, _)) if !in_bounds(position, bounds.as_ref()) => outside += 1,
            Ok((position, shape)) => {
                emit(area.place, position, Some(&shape))?;
                area_count += 1;
            }
            Err(error) => {
                let id = area.place.feature.id.osm();
                eprintln!("Skipping {:?}/{}: {error}", id.osm_type, id.osm_id);
                skipped += 1;
            }
        }
    }
    let mut line_count = 0;
    for (id, line) in lines {
        match line_position(&ways[&id], &nodes) {
            Some(p) if in_bounds(p, bounds.as_ref()) => {
                emit(line, p, None)?;
                line_count += 1;
            }
            Some(_) => outside += 1,
            None => skipped += 1,
        }
    }
    eprintln!(
        "Imported {count} nodes, {area_count} areas and {line_count} lines; skipped {skipped} unresolved geometries and {outside} outside the bounds"
    );
    Ok(timestamp)
}
