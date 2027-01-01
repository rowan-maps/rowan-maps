use crate::{basemap, places};
use anyhow::{Context, Result, bail, ensure};
use fast_mvt::{MvtFeatureRef, MvtGeometry, MvtReaderRef, MvtValueRef};
use pmtiles::{PmTilesReader, TileCoord};
use rowan_features::{FeatureId, OsmId, OsmType};
use rowan_region::format::{TagDecoder, catalog_ids, open_archive};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{fs::File, path::Path};

pub fn region(basemap: &Path, places: &Path, features: &Path) -> Result<()> {
    let mut db = Connection::open_with_flags(features, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening {}", features.display()))?;
    let tx = db.transaction()?;
    let (region, build) = catalog_ids(&tx)?;
    let integrity: String = tx.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(integrity == "ok", "SQLite integrity check: {integrity}");
    ensure!(
        !tx.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "broken SQLite foreign key"
    );
    check_tags(&tx)?;
    check_name_index(&tx)?;
    crate::sqlite::check_addresses(&tx)?;
    crate::sqlite::check_place_addresses(&tx)?;
    let mut extra = tx.prepare("SELECT DISTINCT category FROM extra_categories")?;
    for name in extra.query_map([], |row| row.get::<_, String>(0))? {
        rowan_region::format::category(&name?)?;
    }
    let mut ids = Vec::new();
    let mut query = tx.prepare("SELECT id FROM features ORDER BY id")?;
    for row in query.query_map([], |row| row.get::<_, i64>(0))? {
        let id = row?;
        ensure!(FeatureId::from_raw(id).is_some(), "invalid feature ID {id}");
        ids.push(id);
    }
    let (points, bounds) = places::read_points(&tx)?;
    let place_tiles = check_places(places, &points, bounds, &region, &build)
        .with_context(|| format!("checking {}", places.display()))?;
    let base_tiles =
        check_basemap(basemap, &ids).with_context(|| format!("checking {}", basemap.display()))?;
    println!(
        "Validated {region}: {} features, {} places, {base_tiles} basemap tiles, {place_tiles} place tiles",
        ids.len(),
        points.len()
    );
    Ok(())
}

fn check_name_index(db: &Connection) -> Result<()> {
    let mut names = db.prepare("SELECT DISTINCT key FROM search_names ORDER BY key")?;
    // Older v2 regions have only the name-to-place mapping.
    if !db.table_exists(Some(rusqlite::MAIN_DB), c"search_fts")? {
        return Ok(());
    }
    // The compiler inserts distinct keys in index order. Stream both sides
    // rather than collecting a second dictionary in the validator.
    let mut index = db.prepare("SELECT key FROM search_fts ORDER BY rowid")?;
    let mut expected = names.query([])?;
    let mut actual = index.query([])?;
    loop {
        match (expected.next()?, actual.next()?) {
            (None, None) => return Ok(()),
            (Some(a), Some(b)) if a.get_ref(0)? == b.get_ref(0)? => (),
            _ => bail!("search_fts does not match search_names"),
        }
    }
}

fn check_tags(db: &Connection) -> Result<()> {
    let mut decoder = TagDecoder::new(db)?;
    let mut query = db.prepare("SELECT id,codec,tags FROM tag_sets")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        decoder
            .decode(row.get(1)?, row.get_ref(2)?.as_blob()?)
            .with_context(|| format!("reading tag set {id}"))?;
    }
    Ok(())
}

fn scan(
    archive: &PmTilesReader<File>,
    metadata: &Value,
    mut check: impl FnMut(TileCoord, &str, MvtFeatureRef<'_>) -> Result<()>,
) -> Result<u64> {
    let header = archive.get_header();
    let layers = metadata["vector_layers"]
        .as_array()
        .context("missing vector_layers")?;
    let mut tiles = 0;
    let mut has_features = false;
    let mut entries = 0;
    let mut end = 0;
    let mut min = u8::MAX;
    let mut max = 0;
    for entry in archive.entries() {
        let entry = entry?;
        ensure!(entry.tile_id() >= end, "overlapping tile runs");
        end = entry.tile_id() + u64::from(entry.run_length());
        ensure!(
            entry
                .offset()
                .checked_add(u64::from(entry.length()))
                .is_some_and(|n| n <= header.data_length()),
            "tile outside data section"
        );
        entries += 1;
        // A directory run can reuse the same bytes at several coordinates.
        for id in entry.iter_coords() {
            let coord = TileCoord::from(id);
            let z = coord.z();
            min = min.min(z);
            max = max.max(z);
            tiles += 1;
            let mut read = || -> Result<()> {
                ensure!(
                    (header.min_zoom..=header.max_zoom).contains(&z),
                    "zoom outside archive range"
                );
                let bytes = archive.get_tile_decompressed(id)?.context("missing tile")?;
                let tile = MvtReaderRef::new(&bytes)?;
                // Tilemaker can emit a gzipped, zero-layer MVT after clipping.
                ensure!(
                    bytes.is_empty() || tile.layers().next().is_some(),
                    "invalid MVT payload"
                );
                let mut names = Vec::new();
                for layer in tile.layers() {
                    let name = layer.name();
                    ensure!(!names.contains(&name), "duplicate layer {name}");
                    names.push(name);
                    ensure!(
                        layers.iter().any(|l| l["id"] == name),
                        "undeclared layer {name}"
                    );
                    ensure!(
                        layer.version() == 2 && layer.extent() > 0,
                        "unsupported MVT layer {name}"
                    );
                    if name == "places" {
                        ensure!(
                            layer.extent() == places::EXTENT as u32,
                            "invalid places extent"
                        );
                    }
                    for feature in layer.features() {
                        has_features = true;
                        check(coord, name, feature)
                            .with_context(|| format!("layer {name}, feature {:?}", feature.id()))?;
                    }
                }
                Ok(())
            };
            read().with_context(|| format!("tile {z}/{}/{}", coord.x(), coord.y()))?;
        }
    }
    ensure!(has_features, "archive contains no features");
    ensure!(
        tiles > 0 && min == header.min_zoom && max == header.max_zoom,
        "incorrect archive zoom range"
    );
    ensure!(
        header.n_addressed_tiles().is_none_or(|n| n.get() == tiles)
            && header.n_tile_entries().is_none_or(|n| n.get() == entries),
        "directory counts disagree with header"
    );
    Ok(tiles)
}

fn check_basemap(path: &Path, ids: &[i64]) -> Result<u64> {
    let (archive, metadata) = open_archive(path)?;
    basemap::validate_metadata(&metadata, false)?;
    scan(&archive, &metadata, |_, layer, feature| {
        feature.geometry()?;
        let mut kind = None;
        for property in feature.properties() {
            let (key, value) = property?;
            if key == "osm_type" {
                kind = Some(value);
            }
        }
        if layer == "ocean" {
            return Ok(());
        }
        let Some(MvtValueRef::String(kind)) = kind else {
            bail!("missing osm_type")
        };
        let osm_type = match kind {
            "node" => OsmType::Node,
            "way" => OsmType::Way,
            "relation" => OsmType::Relation,
            _ => bail!("unknown osm_type {kind}"),
        };
        let osm_id = feature.id().context("missing OSM ID")?;
        let id = FeatureId::from_osm(OsmId { osm_type, osm_id }).context("invalid OSM ID")?;
        ensure!(
            ids.binary_search(&id.raw()).is_ok(),
            "unknown {kind}/{osm_id}"
        );
        Ok(())
    })
}

fn check_places(
    path: &Path,
    points: &[places::Point],
    bounds: [f64; 4],
    region: &str,
    build: &str,
) -> Result<u64> {
    let (archive, metadata) = open_archive(path)?;
    ensure!(metadata["region_id"] == region, "region_id mismatch");
    ensure!(metadata["build_id"] == build, "build_id mismatch");
    let header = archive.get_header();
    let max = header.max_zoom;
    ensure!(
        (14..=16).contains(&max) && header.min_zoom >= places::MIN_ZOOM,
        "unsupported places zoom range"
    );
    let layers = metadata["vector_layers"]
        .as_array()
        .context("missing vector_layers")?;
    ensure!(
        layers.len() == 1
            && layers[0]["id"] == "places"
            && layers[0]["minzoom"] == header.min_zoom
            && layers[0]["maxzoom"] == max,
        "invalid places layer metadata"
    );
    // SQLite returns points ordered by ID. One bit per source zoom detects
    // repeats across tiles without keeping all decoded tiles in memory.
    let mut seen = vec![0u8; points.len()];
    let bit = |z: u8| 1u8 << (z - places::MIN_ZOOM);
    let tiles = scan(&archive, &metadata, |coord, _, feature| {
        let id = feature.id().context("missing place ID")?;
        let index = points
            .binary_search_by_key(&id, |point| point.id.raw() as u64)
            .ok()
            .context("unknown place")?;
        let point = &points[index];
        let z = coord.z();
        ensure!(z >= point.first_zoom(max), "unexpected place {id} at z{z}");
        ensure!(seen[index] & bit(z) == 0, "duplicate place {id} at z{z}");
        seen[index] |= bit(z);
        let (tile, x, y) = point.tile(z)?;
        ensure!(
            TileCoord::from(tile) == coord
                && feature.geometry()? == MvtGeometry::Point((x, y).into()),
            "incorrect coordinates for place {id}"
        );
        let tags = feature.properties_vec()?;
        ensure!(
            tags.len() == point.labels.len() + 2
                && tags.contains(&("category", MvtValueRef::String(&point.category)))
                && tags.contains(&("rank", MvtValueRef::UInt(point.rank.into())))
                && point
                    .labels
                    .iter()
                    .all(|(key, value)| tags.contains(&(key.as_str(), MvtValueRef::String(value)))),
            "incorrect attributes for place {id}"
        );
        Ok(())
    })?;
    for (point, mask) in points.iter().zip(seen) {
        for z in point.first_zoom(max)..=max {
            ensure!(
                mask & bit(z) != 0,
                "missing place {} at z{z}",
                point.id.raw()
            );
        }
    }
    let actual = [
        header.min_longitude,
        header.min_latitude,
        header.max_longitude,
        header.max_latitude,
    ];
    ensure!(
        actual
            .into_iter()
            .zip(bounds)
            .all(|(a, b)| (a - b).abs() < 0.5e-7),
        "incorrect places bounds"
    );
    Ok(tiles)
}
