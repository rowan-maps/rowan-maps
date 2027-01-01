//! Read-only access to an installed Rowan region.
//!
//! ```no_run
//! use rowan_features::FeatureId;
//! use rowan_region::Region;
//!
//! # fn main() -> anyhow::Result<()> {
//! let mut region = Region::open("data/ru-saint-petersburg")?;
//! let id = FeatureId::from_raw(911_878).unwrap();
//! if let Some(details) = region.lookup(id)? {
//!     println!("{:?}: {:?}", details.feature.id.osm(), details.feature.tags);
//! }
//! # Ok(())
//! # }
//! ```

pub mod format;
mod search;
pub use search::{AddressHit, SearchBounds, SearchHit};
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, ensure};
pub use format::Manifest;
use format::{BASEMAP, FEATURES, PLACES, TagDecoder};
use rowan_features::{Category, Feature, FeatureId, GeometryType, Place, Position, classify};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

/// One read-only SQLite connection and its regional decompression dictionary.
/// Reuse this handle on a worker thread. Open a new handle when switching builds.
pub struct Region {
    manifest: Manifest,
    db: Connection,
    decoder: TagDecoder,
    search_words: Option<fst::Set<Vec<u8>>>,
    street_words: Option<fst::Set<Vec<u8>>>,
    localities: Option<std::collections::HashSet<String>>,
    // The on-disk links are ordered by street. Build the reverse lookup
    // lazily for cards rather than scanning the region for each visible row.
    place_buildings: Option<Vec<(i64, i64)>>,
}

#[derive(Debug)]
pub struct FeatureDetails {
    pub feature: Feature,
    /// Categories inferred from all source tags, including non-searchable ones.
    pub categories: Vec<Category>,
    /// Original node coordinates. Areas may have a separate place marker.
    pub position: Option<Position>,
    pub place: Option<Place>,
}

impl Region {
    /// Open a directory previously verified by `map-compiler validate --region`.
    /// Checks headers and metadata only; does not scan tiles or compute hashes.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref();
        let manifest = Manifest::read(dir)?;
        let db = Connection::open_with_flags(dir.join(FEATURES), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // Installed directories are immutable. Keep one read snapshot until
        // the connection closes instead of reacquiring locks for every tap.
        db.execute_batch("BEGIN DEFERRED")?;
        let (region, build) = format::catalog_ids(&db)?;
        ensure!(region == manifest.region_id, "manifest region_id mismatch");
        ensure!(build == manifest.build_id, "manifest build_id mismatch");
        let (compiler, timestamp) = format::catalog_versions(&db)?;
        ensure!(
            compiler == manifest.compiler_version,
            "manifest compiler_version mismatch"
        );
        ensure!(
            timestamp == manifest.osm_timestamp,
            "manifest osm_timestamp mismatch"
        );
        let (base, _) = format::open_archive(&dir.join(BASEMAP)).context(BASEMAP)?;
        let h = base.get_header();
        ensure!(
            manifest.bounds
                == [
                    h.min_longitude,
                    h.min_latitude,
                    h.max_longitude,
                    h.max_latitude
                ],
            "manifest bounds mismatch"
        );
        let (_, places) = format::open_archive(&dir.join(PLACES)).context(PLACES)?;
        ensure!(
            places["region_id"] == region && places["build_id"] == build,
            "places archive does not match catalog"
        );
        let decoder = TagDecoder::new(&db)?;
        Ok(Self {
            manifest,
            db,
            decoder,
            search_words: None,
            street_words: None,
            localities: None,
            place_buildings: None,
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// An inferred address belongs to the enclosing building, not the
    /// place's own OSM metadata. Legacy maps have no such links.
    pub fn building_address(&mut self, place: FeatureId) -> Result<Option<String>> {
        let links = match &self.place_buildings {
            Some(links) => links,
            None => {
                let mut links = Vec::new();
                if self.db.table_exists(None, c"place_addresses")? {
                    let mut statement = self.db.prepare(
                        "SELECT place_id,building_id FROM place_addresses
                         WHERE building_id IS NOT NULL",
                    )?;
                    let mut rows = statement.query([])?;
                    while let Some(row) = rows.next()? {
                        links.push((row.get(0)?, row.get(1)?));
                    }
                    links.sort_unstable();
                    links.shrink_to_fit();
                }
                self.place_buildings.insert(links)
            }
        };
        let Ok(i) = links.binary_search_by_key(&place.raw(), |&(id, _)| id) else {
            return Ok(None);
        };
        let building = FeatureId::from_raw(links[i].1).context("invalid address building ID")?;
        let details = self.lookup(building)?.context("missing address building")?;
        let tags = &details.feature.tags;
        let street = tags
            .get("addr:street")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| tags.get("addr:place"))
            .context("missing building street")?;
        let number = tags
            .get("addr:housenumber")
            .context("missing building number")?;
        Ok(Some(format!("{}, {}", street.trim(), number.trim())))
    }

    /// A missing ID returns `Ok(None)`. Broken rows and decoding errors are errors.
    pub fn lookup(&mut self, id: FeatureId) -> Result<Option<FeatureDetails>> {
        lookup(&self.db, &mut self.decoder, id)
            .with_context(|| format!("reading feature {}", id.raw()))
    }
}

fn lookup(
    db: &Connection,
    decoder: &mut TagDecoder,
    id: FeatureId,
) -> Result<Option<FeatureDetails>> {
    let mut statement = db.prepare_cached(
        "SELECT f.osm_version,f.geometry_type,f.lon_e7,f.lat_e7,t.codec,t.tags,
                p.lon_e7,p.lat_e7,p.category
         FROM features f LEFT JOIN tag_sets t ON t.id=f.tag_set_id
         LEFT JOIN places p ON p.id=f.id WHERE f.id=?",
    )?;
    let mut rows = statement.query([id.raw()])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let geometry_type = match row.get::<_, i32>(1)? {
        0 => GeometryType::Point,
        1 => GeometryType::Line,
        2 => GeometryType::Area,
        value => anyhow::bail!("invalid geometry type {value}"),
    };
    let position = if geometry_type == GeometryType::Point {
        Some(Position {
            lon_e7: row.get(2)?,
            lat_e7: row.get(3)?,
        })
    } else {
        None
    };
    let tags = decoder.decode(row.get(4)?, row.get_ref(5)?.as_blob()?)?;
    let categories = classify(&tags);
    let feature = Feature {
        id,
        geometry_type,
        osm_version: row.get(0)?,
        tags,
    };
    let place = if let Some(primary) = row.get::<_, Option<String>>(8)? {
        let mut categories = vec![format::category(&primary)?];
        let mut extra = db.prepare_cached(
            "SELECT category FROM extra_categories WHERE place_id=? ORDER BY rank",
        )?;
        let mut extras = extra.query([id.raw()])?;
        while let Some(extra) = extras.next()? {
            categories.push(format::category(extra.get_ref(0)?.as_str()?)?);
        }
        Some(Place {
            feature_id: id,
            position: Position {
                lon_e7: row.get(6)?,
                lat_e7: row.get(7)?,
            },
            categories,
        })
    } else {
        None
    };
    Ok(Some(FeatureDetails {
        feature,
        categories,
        position,
        place,
    }))
}
