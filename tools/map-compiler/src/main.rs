mod features;
mod geometry;
mod sqlite;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use features::{Candidate, Scope, node_position};
use geometry::{Nodes, Ways, area_position, in_bounds};
use osmpbf::{BlobDecode, BlobReader, Element, HeaderBBox, RelMemberType};
use rowan_features::{Category, Feature, GeometryType, OsmId, Place, Position};
use std::{
    collections::BTreeMap,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(about = "Extract places or feature metadata from a current OSM PBF snapshot")]
struct Args {
    #[arg(long)]
    input: PathBuf,
    /// Write a regional SQLite database (.sqlite) or a debug JSON Lines file (.jsonl).
    #[arg(long)]
    output: PathBuf,
    /// Region identifier for SQLite, defaults to the input name without .osm.pbf.
    #[arg(long)]
    region_id: Option<String>,
    /// Include non-catalog features in JSONL. SQLite always includes them.
    #[arg(long, conflicts_with = "region_id")]
    all_features: bool,
}

impl Candidate {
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

fn write_jsonl(input: &Path, out: &mut impl Write, all_features: bool) -> Result<()> {
    let mut write = |row: ExportRow<'_>| -> Result<()> {
        serde_json::to_writer(&mut *out, &row)?;
        writeln!(out)?;
        Ok(())
    };
    if all_features {
        import_features(input, |item, position| {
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
        import(input, |feature, place| {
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

fn import_features(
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
        let Element::Relation(ref r) = element else {
            return Ok(());
        };
        let Some(place) = Candidate::read(&element, Scope::Places)? else {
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
        let Element::Way(ref w) = element else {
            return Ok(());
        };
        if let Some(place) = Candidate::read(&element, Scope::Places)?
            && place.feature.geometry_type == GeometryType::Area
        {
            areas.push(Area {
                place,
                outer: vec![w.id()],
                inner: vec![],
            });
        } else if !ways.contains_key(&w.id()) {
            return Ok(());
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
        if let Some(place) = Candidate::read(&element, Scope::Places)? {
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
    ensure!(
        !args.all_features || args.output.extension().is_some_and(|ext| ext == "jsonl"),
        "--all-features requires .jsonl output"
    );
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
        write_jsonl(&args.input, &mut out, args.all_features)
            .with_context(|| format!("reading {}", args.input.display()))?;
        out.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist(&args.output)?;
    Ok(())
}
