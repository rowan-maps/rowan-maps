use anyhow::{Context, Result, ensure};
use geo::{Area, Contains, Coord, InteriorPoint, LineString, MultiPolygon, Polygon, Validation};
use rowan_features::Position;
use std::collections::HashMap;

pub type Nodes = HashMap<i64, Option<Position>>;
pub type Ways = HashMap<i64, Vec<i64>>;

/// Halfway along the way, not the midpoint of its bounding box. Missing
/// references must not create artificial connections across a clipped extract.
pub fn line_position(ids: &[i64], nodes: &Nodes) -> Option<Position> {
    let points = ids
        .iter()
        .map(|id| {
            nodes
                .get(id)
                .copied()
                .flatten()
                .map(|p| geo::Point::new(p.lon_e7 as f64 / 1e7, p.lat_e7 as f64 / 1e7))
        })
        .collect::<Option<Vec<_>>>()?;
    use geo::{Distance, Haversine, InterpolatePoint};
    let length = |p: &[geo::Point]| Haversine.distance(p[0], p[1]);
    let mut remaining = points.windows(2).map(length).sum::<f64>() / 2.;
    for pair in points.windows(2) {
        let distance = length(pair);
        if distance > 0. && remaining <= distance {
            let point = Haversine.point_at_ratio_between(pair[0], pair[1], remaining / distance);
            return Some(Position {
                lon_e7: (point.x() * 1e7).round() as i32,
                lat_e7: (point.y() * 1e7).round() as i32,
            });
        }
        remaining -= distance;
    }
    None
}

pub fn in_bounds(position: Position, bounds: Option<&osmpbf::HeaderBBox>) -> bool {
    let e7 = |degrees: f64| (degrees * 1e7).round() as i32;
    bounds.is_none_or(|b| {
        (e7(b.left)..=e7(b.right)).contains(&position.lon_e7)
            && (e7(b.bottom)..=e7(b.top)).contains(&position.lat_e7)
    })
}

/// Join unordered, possibly reversed way fragments by OSM node ID, never by
/// approximate coordinates. Reject ambiguous junctions rather than guessing.
fn rings(mut parts: Vec<&[i64]>, nodes: &Nodes) -> Result<Vec<LineString>> {
    let mut result = Vec::new();
    ensure!(parts.iter().all(|p| p.len() >= 2), "missing or short way");
    while let Some(first) = parts.pop() {
        let mut ring = first.to_vec();
        while ring.first() != ring.last() {
            let end = ring.last();
            let mut candidates = parts
                .iter()
                .enumerate()
                .filter(|(_, p)| p.first() != p.last() && (p.first() == end || p.last() == end));
            let (index, _) = candidates.next().context("open ring")?;
            ensure!(candidates.next().is_none(), "ambiguous junction");
            let part = parts.swap_remove(index);
            if part.first() == end {
                ring.extend_from_slice(&part[1..]);
            } else {
                ring.extend(part.iter().rev().skip(1));
            }
        }
        ensure!(ring.len() >= 4, "short ring");
        let coords = ring
            .iter()
            .map(|id| {
                let p = nodes.get(id).copied().flatten().context("missing node")?;
                Ok(Coord {
                    x: f64::from(p.lon_e7),
                    y: f64::from(p.lat_e7),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        result.push(LineString(coords));
    }
    Ok(result)
}

pub fn resolve_area(
    outer: Vec<&[i64]>,
    inner: Vec<&[i64]>,
    nodes: &Nodes,
) -> Result<(Position, MultiPolygon)> {
    let mut polygons: Vec<_> = rings(outer, nodes)?
        .into_iter()
        .map(|ring| Polygon::new(ring, vec![]))
        .collect();
    for hole in rings(inner, nodes)? {
        let shell = polygons
            .iter_mut()
            .filter(|poly| poly.contains(&hole))
            .min_by(|a, b| a.unsigned_area().total_cmp(&b.unsigned_area()))
            .context("hole outside shell")?;
        shell.interiors_push(hole);
    }
    let area = MultiPolygon(polygons);
    ensure!(area.is_valid(), "invalid polygon");
    let point = area.interior_point().context("no interior point")?;
    let position = Position {
        lon_e7: point.x().round() as i32,
        lat_e7: point.y().round() as i32,
    };
    ensure!(
        area.contains(&geo::Point::new(
            position.lon_e7 as f64,
            position.lat_e7 as f64
        )),
        "rounded point outside polygon"
    );
    Ok((position, area))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_anchor_follows_length_and_rejects_missing_nodes() {
        let point = |lon_e7, lat_e7| Some(Position { lon_e7, lat_e7 });
        let nodes = Nodes::from([
            (1, point(0, 0)),
            (2, point(10000, 0)),
            (3, point(10000, 30000)),
        ]);
        assert_eq!(line_position(&[1, 2, 2, 3], &nodes), point(10000, 10000));
        assert_eq!(line_position(&[1, 4, 3], &nodes), None);
        assert_eq!(line_position(&[1, 1], &nodes), None);
    }

    #[test]
    fn clip_to_declared_bounds_after_resolving_geometry() {
        let bounds = osmpbf::HeaderBBox {
            left: 30.042,
            right: 30.63,
            bottom: 59.796,
            top: 60.071,
        };
        let edge = Position {
            lon_e7: 300420000,
            lat_e7: 600710000,
        };
        assert!(in_bounds(edge, Some(&bounds)));
        assert!(!in_bounds(
            Position {
                lon_e7: edge.lon_e7 - 1,
                ..edge
            },
            Some(&bounds)
        ));
        assert!(!in_bounds(
            Position {
                lat_e7: edge.lat_e7 + 1,
                ..edge
            },
            Some(&bounds)
        ));
        assert!(in_bounds(edge, None));
    }
}
