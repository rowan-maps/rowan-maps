//! Wire-format helpers shared with the offline map compiler.

use anyhow::{Context, Result, ensure};
use pmtiles::{PmTilesReader, TileType};
use rowan_features::Category;
use rusqlite::{Connection, OptionalExtension};
use serde::{
    Deserialize, Serialize,
    de::value::{Error as DecodeError, StrDeserializer},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
};

pub const BASEMAP: &str = "basemap.pmtiles";
pub const PLACES: &str = "places.pmtiles";
pub const FEATURES: &str = "features.sqlite";
pub const ROUTING: &str = "routing.tar";
pub const MANIFEST: &str = "manifest.json";
pub const FORMAT_VERSION: u32 = 2;
pub const ARTIFACTS: [&str; 4] = [BASEMAP, PLACES, FEATURES, ROUTING];

#[derive(Debug, Deserialize, Serialize)]
pub struct Manifest {
    pub format_version: u32,
    pub region_id: String,
    pub build_id: String,
    pub compiler_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub osm_timestamp: Option<i64>,
    /// West, south, east, north in WGS84 degrees.
    pub bounds: [f64; 4],
    pub files: BTreeMap<String, Artifact>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub size_bytes: u64,
    pub sha256: String,
}

impl Manifest {
    /// Check the package layout and lengths, without hashing the archives.
    pub fn read(dir: &Path) -> Result<Self> {
        let path = dir.join(MANIFEST);
        ensure!(
            path.symlink_metadata()?.is_file(),
            "{MANIFEST} must be a regular file"
        );
        let manifest: Self =
            serde_json::from_slice(&fs::read(path)?).context("invalid manifest.json")?;
        ensure!(
            matches!(manifest.format_version, 1 | FORMAT_VERSION),
            "unsupported manifest format_version"
        );
        ensure!(
            !manifest.region_id.trim().is_empty() && !manifest.build_id.is_empty(),
            "empty region or build ID"
        );
        let [west, south, east, north] = manifest.bounds;
        ensure!(
            -180. <= west
                && west < east
                && east <= 180.
                && -90. <= south
                && south < north
                && north <= 90.,
            "invalid manifest bounds"
        );
        let expected: &[&str] = if manifest.format_version == 1 {
            ensure!(
                !dir.join(ROUTING).try_exists()?,
                "unexpected routing.tar in v1 region"
            );
            &[BASEMAP, PLACES, FEATURES]
        } else {
            &ARTIFACTS
        };
        // The manifest covers a standalone catalog, not pending SQLite changes.
        for suffix in ["-wal", "-shm", "-journal"] {
            let name = format!("{FEATURES}{suffix}");
            ensure!(
                !dir.join(&name).try_exists()?,
                "unexpected SQLite sidecar {name}"
            );
        }
        for &name in expected {
            let entry = manifest
                .files
                .get(name)
                .with_context(|| format!("missing {name} in manifest"))?;
            let info = dir
                .join(name)
                .symlink_metadata()
                .with_context(|| format!("reading {name}"))?;
            ensure!(info.is_file(), "{name} must be a regular file");
            ensure!(
                entry.size_bytes > 0 && info.len() == entry.size_bytes,
                "size mismatch for {name}"
            );
            ensure!(
                entry.sha256.len() == 64
                    && entry
                        .sha256
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "invalid SHA-256 for {name}"
            );
        }
        ensure!(
            manifest.files.len() == expected.len(),
            "unexpected files in manifest"
        );
        Ok(manifest)
    }
}

pub fn open_archive(path: &Path) -> Result<(PmTilesReader<File>, Value)> {
    let archive = PmTilesReader::new_with_path(path)?;
    let header = archive.get_header();
    ensure!(
        header.spec_version() == 3 && header.tile_type == TileType::Mvt,
        "expected PMTiles v3 with MVT tiles"
    );
    let size = fs::metadata(path)?.len();
    ensure!(
        header.data_length() > 0
            && header
                .data_offset()
                .checked_add(header.data_length())
                .is_some_and(|end| end <= size),
        "empty or truncated tile data"
    );
    let metadata = serde_json::from_str(&archive.get_metadata()?)?;
    Ok((archive, metadata))
}

pub fn catalog_ids(db: &Connection) -> Result<(String, String)> {
    let pragma = |key| db.pragma_query_value(None, key, |r| r.get::<_, i32>(0));
    ensure!(
        pragma("application_id")? == 0x52574E50 && pragma("user_version")? == 2,
        "expected Rowan features.sqlite v2"
    );
    let metadata = |key: &str| {
        db.query_row("SELECT value FROM metadata WHERE key=?", [key], |r| {
            r.get::<_, String>(0)
        })
    };
    let version: i64 = db.query_row(
        "SELECT value FROM metadata WHERE key='classification_version'",
        [],
        |row| row.get(0),
    )?;
    ensure!(version == 2, "unsupported classification version {version}");
    Ok((metadata("region_id")?, metadata("build_id")?))
}

pub fn category(name: &str) -> Result<Category> {
    Ok(Category::deserialize(StrDeserializer::<DecodeError>::new(
        name,
    ))?)
}

/// Build one FTS document per distinct alias. The compiler calls this in its
/// import transaction; readers of older v2 packages use a private temp table.
pub fn build_name_index(db: &Connection) -> Result<()> {
    let schema = if db.is_readonly(rusqlite::MAIN_DB)? {
        "temp"
    } else {
        "main"
    };
    // Keep token positions: SQLite's Unicode tables can split a Rust word
    // into a phrase, which FTS5 cannot query with detail=none.
    db.execute_batch(&format!(
        "CREATE VIRTUAL TABLE {schema}.search_fts USING fts5(
             key, columnsize=0, tokenize=\"unicode61 remove_diacritics 0 categories 'L* N* M* Co'\"
         );
         INSERT INTO {schema}.search_fts(key)
             SELECT DISTINCT key FROM main.search_names ORDER BY key;
         INSERT INTO {schema}.search_fts(search_fts) VALUES('optimize');
         INSERT INTO {schema}.search_fts(search_fts) VALUES('integrity-check');"
    ))?;
    Ok(())
}

pub fn category_name(category: Category) -> Result<String> {
    let serde_json::Value::String(name) = serde_json::to_value(category)? else {
        anyhow::bail!("expected a string category");
    };
    Ok(name)
}

pub fn catalog_versions(db: &Connection) -> Result<(String, Option<i64>)> {
    let compiler = db.query_row(
        "SELECT value FROM metadata WHERE key='compiler_version'",
        [],
        |r| r.get(0),
    )?;
    let timestamp = db
        .query_row(
            "SELECT value FROM metadata WHERE key='osm_timestamp'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok((compiler, timestamp))
}

pub type Tags = BTreeMap<String, String>;

pub struct TagDecoder {
    decoder: Option<zstd::bulk::Decompressor<'static>>,
}

impl TagDecoder {
    pub fn new(db: &Connection) -> Result<Self> {
        let dictionary: Option<Vec<u8>> = db
            .query_row(
                "SELECT value FROM metadata WHERE key='compression_dictionary'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let decoder = dictionary
            .as_deref()
            .map(zstd::bulk::Decompressor::with_dictionary)
            .transpose()?;
        Ok(Self { decoder })
    }

    pub fn decode(&mut self, codec: i32, raw: &[u8]) -> Result<Tags> {
        let decoded;
        let tags = match codec {
            0 => raw,
            1 => {
                // The compiler writes frames with a known size. Avoid reserving
                // the maximum PBF block size for every small lookup.
                const LIMIT: u64 = 32 * 1024 * 1024;
                let size = zstd::zstd_safe::get_frame_content_size(raw)
                    .map_err(|_| anyhow::anyhow!("invalid Zstandard frame"))?
                    .unwrap_or(LIMIT);
                ensure!(size <= LIMIT, "oversized tag set");
                decoded = self
                    .decoder
                    .as_mut()
                    .context("missing compression dictionary")?
                    .decompress(raw, size as usize)?;
                &decoded
            }
            _ => anyhow::bail!("unsupported tag codec {codec}"),
        };
        Ok(serde_json::from_slice(tags)?)
    }
}
