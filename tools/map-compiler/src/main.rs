mod basemap;
mod features;
mod geometry;
mod import;
mod jsonl;
mod ocean;
mod places;
mod region;
mod routing;
mod sqlite;
mod validate;

use anyhow::{Context, Result, ensure};
use clap::{Args, Parser};
use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(
    version,
    about = "Compile offline map data from an OpenStreetMap PBF snapshot"
)]
enum Command {
    /// Build and validate a complete region in a new directory.
    Build {
        #[command(flatten)]
        files: Files,
        #[command(flatten)]
        base: BaseOptions,
        /// Valhalla 3.9.3 tile builder (defaults to PATH lookup).
        #[arg(long, default_value = "valhalla_build_tiles")]
        valhalla: PathBuf,
        #[command(flatten)]
        zoom: Zoom,
        #[command(flatten)]
        region: RegionId,
    },
    /// Check both vector archives against a regional feature database.
    Validate {
        /// Check a complete directory including its manifest instead of three files.
        #[arg(long, conflicts_with_all = ["basemap", "places", "features"])]
        region: Option<PathBuf>,
        #[arg(long, required_unless_present = "region")]
        basemap: Option<PathBuf>,
        #[arg(long, required_unless_present = "region")]
        places: Option<PathBuf>,
        #[arg(long, required_unless_present = "region")]
        features: Option<PathBuf>,
    },
    /// Build vector point tiles from a Rowan features database.
    Places {
        #[command(flatten)]
        files: Files,
        #[command(flatten)]
        zoom: Zoom,
    },
    /// Build a PMTiles vector basemap using Tilemaker.
    Basemap {
        #[command(flatten)]
        files: Files,
        #[command(flatten)]
        base: BaseOptions,
    },
    /// Build a regional SQLite database of features and searchable places.
    Features {
        #[command(flatten)]
        files: Files,
        #[command(flatten)]
        region: RegionId,
    },
    /// Export the place catalog as JSON Lines for inspection.
    Export {
        #[command(flatten)]
        files: Files,
        /// Export all supported feature metadata instead of the place catalog.
        #[arg(long)]
        all_features: bool,
    },
}

#[derive(Args)]
struct Zoom {
    /// Highest places source zoom; clients can overzoom beyond this level.
    #[arg(long, default_value_t = 14, value_parser = clap::value_parser!(u8).range(14..=16))]
    max_zoom: u8,
}

#[derive(Args)]
struct RegionId {
    /// Region identifier (defaults to the input filename without .osm.pbf).
    #[arg(long)]
    region_id: Option<String>,
}

impl RegionId {
    fn resolve<'a>(&'a self, input: &'a Path) -> Result<&'a str> {
        self.region_id
            .as_deref()
            .or_else(|| {
                let stem = input.file_stem()?.to_str()?;
                Some(stem.strip_suffix(".osm").unwrap_or(stem))
            })
            .filter(|s| !s.trim().is_empty())
            .context("provide a nonempty --region-id")
    }
}

#[derive(Args)]
struct BaseOptions {
    /// Regional ocean polygons in WGS84 (.shp with .shx and .dbf).
    #[arg(long, conflicts_with = "inland")]
    ocean: Option<PathBuf>,
    /// Explicitly omit the marine layer for a landlocked region.
    #[arg(long)]
    inland: bool,
    #[command(flatten)]
    cache: ocean::Cache,
    /// Tilemaker executable (defaults to PATH lookup).
    #[arg(long, default_value = "tilemaker")]
    tilemaker: PathBuf,
}

impl BaseOptions {
    fn write(&self, files: &Files, temp: &Path) -> Result<()> {
        let mask = if self.inland || self.ocean.is_some() {
            self.ocean.clone()
        } else {
            self.cache.prepare(
                &files.input,
                &files.output,
                temp.parent().context("missing work directory")?,
            )?
        };
        basemap::write(
            &files.input,
            temp,
            &self.tilemaker,
            mask.as_deref(),
            &files.output,
        )
    }
}

#[derive(Args)]
struct Files {
    /// Source OSM PBF snapshot, or features.sqlite for places.
    #[arg(long)]
    input: PathBuf,
    /// New directory for build, otherwise a file replaced only on success.
    #[arg(long)]
    output: PathBuf,
}

impl Files {
    fn write(&self, filename: &str, generate: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let Files { input, output } = self;
        if output.exists() {
            ensure!(
                input.canonicalize()? != output.canonicalize()?,
                "output would overwrite input"
            );
        }
        let dir = tempfile::tempdir_in(output.parent().unwrap_or(Path::new(".")))?;
        // Tilemaker requires a nonexistent destination with a .pmtiles suffix.
        let temp = dir.path().join(filename);
        generate(&temp)?;
        std::fs::File::options()
            .write(true)
            .open(&temp)?
            .sync_all()?;
        std::fs::rename(&temp, output)?;
        Ok(())
    }
}

fn main() -> Result<()> {
    match &Command::parse() {
        Command::Build {
            files,
            base,
            valhalla,
            zoom,
            region,
        } => region::build(
            files,
            base,
            valhalla,
            zoom.max_zoom,
            region.resolve(&files.input)?,
        ),
        Command::Validate {
            region: Some(path), ..
        } => region::check(path),
        Command::Validate {
            basemap: Some(basemap),
            places: Some(places),
            features: Some(features),
            ..
        } => validate::region(basemap, places, features, routing::Ways::new()),
        Command::Validate { .. } => anyhow::bail!("provide --region or all three file paths"),
        Command::Places { files, zoom } => files.write("result.pmtiles", |temp| {
            places::write(&files.input, temp, zoom.max_zoom)
        }),
        Command::Basemap { files, base } => {
            files.write("result.pmtiles", |temp| base.write(files, temp))
        }
        Command::Features { files, region } => files.write("result.sqlite", |temp| {
            let region = region.resolve(&files.input)?;
            sqlite::write(&files.input, temp, region)
                .with_context(|| format!("compiling {}", files.input.display()))
        }),
        Command::Export {
            files,
            all_features,
        } => files.write("result.jsonl", |temp| {
            let mut out = BufWriter::new(std::fs::File::create(temp)?);
            jsonl::write(&files.input, &mut out, *all_features)
                .with_context(|| format!("reading {}", files.input.display()))?;
            Ok(out.flush()?)
        }),
    }
}
