mod geometry;
mod sqlite;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use geometry::{Nodes, Ways, area_position, in_bounds};
use osmpbf::{BlobDecode, BlobReader, Element, HeaderBBox, RelMemberType};
use rowan_features::{
    Category, Feature, FeatureId, GeometryType, OsmId, OsmType, Place, Position, classify,
};
use std::{
    collections::BTreeMap,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(about = "Extract places from a current OSM PBF snapshot")]
struct Args {
    #[arg(long)]
    input: PathBuf,
    /// Write a regional SQLite database (.sqlite) or a debug JSON Lines file (.jsonl).
    #[arg(long)]
    output: PathBuf,
    /// Region identifier for SQLite, defaults to the input name without .osm.pbf.
    #[arg(long)]
    region_id: Option<String>,
}

struct Candidate {
    feature: Feature,
    categories: Vec<Category>,
}

impl Candidate {
    fn new<'a>(
        osm_type: OsmType,
        geometry_type: GeometryType,
        id: i64,
        version: Option<i32>,
        tags: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    ) -> Result<Option<Self>> {
        let categories = classify(tags.clone());
        if categories.is_empty() || id <= 0 {
            return Ok(None);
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

    fn emit(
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

// Keep the debug JSONL format independent of the in-memory model.
#[derive(serde::Serialize)]
struct PlaceRow<'a> {
    #[serde(flatten)]
    source: OsmId,
    osm_version: Option<u32>,
    #[serde(flatten)]
    position: Position,
    categories: &'a [Category],
    tags: &'a BTreeMap<String, String>,
}

struct Area {
    place: Candidate,
    outer: Vec<i64>,
    inner: Vec<i64>,
}

impl Area {
    fn position(&self, ways: &Ways, nodes: &Nodes) -> Result<Position> {
        let parts = |ids: &[i64]| ids.iter().map(|id| ways[id].as_slice()).collect();
        area_position(parts(&self.outer), parts(&self.inner), nodes)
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

fn import(
    input: &Path,
    mut emit: impl FnMut(&Feature, &Place) -> Result<()>,
) -> Result<Option<i64>> {
    // Scan dependencies in reverse order so we only retain nodes needed for POI geometry.
    let mut areas = Vec::new();
    let mut ways = Ways::new();
    let mut skipped = 0;
    let mut outside = 0;
    let (bounds, timestamp) = scan(input, |element| {
        let Element::Relation(r) = element else {
            return Ok(());
        };
        if !r
            .tags()
            .any(|(k, v)| k == "type" && matches!(v, "multipolygon" | "boundary"))
        {
            return Ok(());
        }
        let Some(place) = Candidate::new(
            OsmType::Relation,
            GeometryType::Area,
            r.id(),
            r.info().version(),
            r.tags(),
        )?
        else {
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
    scan(input, |element| {
        let Element::Way(w) = element else {
            return Ok(());
        };
        let candidate = Candidate::new(
            OsmType::Way,
            GeometryType::Area,
            w.id(),
            w.info().version(),
            w.tags(),
        )?;
        if candidate.is_none() && !ways.contains_key(&w.id()) {
            return Ok(());
        }
        let refs: Vec<_> = w.refs().collect();
        if let Some(place) = candidate
            && refs.len() >= 4
            && refs.first() == refs.last()
            && place.feature.tags.get("area").is_none_or(|v| v != "no")
        {
            areas.push(Area {
                place,
                outer: vec![w.id()],
                inner: vec![],
            });
        } else if !ways.contains_key(&w.id()) {
            return Ok(());
        }
        for &id in &refs {
            nodes.entry(id).or_default();
        }
        ways.insert(w.id(), refs);
        Ok(())
    })?;
    let mut count = 0;
    scan(input, |element| {
        let (id, position, place) = match element {
            Element::Node(n) => (
                n.id(),
                Position {
                    lon_e7: n.decimicro_lon(),
                    lat_e7: n.decimicro_lat(),
                },
                Candidate::new(
                    OsmType::Node,
                    GeometryType::Point,
                    n.id(),
                    n.info().version(),
                    n.tags(),
                )?,
            ),
            Element::DenseNode(n) => (
                n.id(),
                Position {
                    lon_e7: n.decimicro_lon(),
                    lat_e7: n.decimicro_lat(),
                },
                Candidate::new(
                    OsmType::Node,
                    GeometryType::Point,
                    n.id(),
                    n.info().map(|i| i.version()),
                    n.tags(),
                )?,
            ),
            _ => return Ok(()),
        };
        if let Some(slot) = nodes.get_mut(&id) {
            *slot = Some(position);
        }
        if let Some(place) = place {
            if !in_bounds(position, bounds.as_ref()) {
                outside += 1;
                return Ok(());
            }
            place.emit(position, &mut emit)?;
            count += 1;
        }
        Ok(())
    })?;
    let mut area_count = 0;
    for area in areas {
        match area.position(&ways, &nodes) {
            Ok(position) if !in_bounds(position, bounds.as_ref()) => outside += 1,
            Ok(position) => {
                area.place.emit(position, &mut emit)?;
                area_count += 1;
            }
            Err(error) => {
                let id = area.place.feature.id.osm();
                eprintln!("Skipping {:?}/{}: {error}", id.osm_type, id.osm_id);
                skipped += 1;
            }
        }
    }
    eprintln!(
        "Imported {count} nodes and {area_count} areas; skipped {skipped} unresolved areas and {outside} places outside the bounds"
    );
    Ok(timestamp)
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.output.exists() {
        ensure!(
            args.input.canonicalize()? != args.output.canonicalize()?,
            "output would overwrite input"
        );
    }
    let temp = tempfile::NamedTempFile::new_in(args.output.parent().unwrap_or(Path::new(".")))?;
    if args.output.extension().is_some_and(|ext| ext == "sqlite") {
        let region = args
            .region_id
            .as_deref()
            .or_else(|| {
                let stem = args.input.file_stem()?.to_str()?;
                Some(stem.strip_suffix(".osm").unwrap_or(stem))
            })
            .filter(|s| !s.trim().is_empty())
            .context("provide a nonempty --region-id")?;
        sqlite::write(&args.input, temp.path(), region)
            .with_context(|| format!("compiling {}", args.input.display()))?;
    } else {
        ensure!(
            args.region_id.is_none(),
            "--region-id requires .sqlite output"
        );
        let mut out = BufWriter::new(temp.as_file());
        import(&args.input, |feature, place| {
            let row = PlaceRow {
                source: feature.id.osm(),
                osm_version: feature.osm_version,
                position: place.position,
                categories: &place.categories,
                tags: &feature.tags,
            };
            serde_json::to_writer(&mut out, &row)?;
            writeln!(out)?;
            Ok(())
        })
        .with_context(|| format!("reading {}", args.input.display()))?;
        out.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist(&args.output)?;
    Ok(())
}
