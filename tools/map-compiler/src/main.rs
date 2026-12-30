mod basemap;
mod features;
mod geometry;
mod import;
mod jsonl;
mod ocean;
mod places;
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
    /// Check both vector archives against a regional feature database.
    Validate {
        #[arg(long)]
        basemap: PathBuf,
        #[arg(long)]
        places: PathBuf,
        #[arg(long)]
        features: PathBuf,
    },
    /// Build vector point tiles from a Rowan features database.
    Places {
        #[command(flatten)]
        files: Files,
        /// Highest source zoom; clients can overzoom beyond this level.
        #[arg(long, default_value_t = 14, value_parser = clap::value_parser!(u8).range(14..=16))]
        max_zoom: u8,
    },
    /// Build a PMTiles vector basemap using Tilemaker.
    Basemap {
        #[command(flatten)]
        files: Files,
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
    },
    /// Build a regional SQLite database of features and searchable places.
    Features {
        #[command(flatten)]
        files: Files,
        /// Region identifier (defaults to the input filename without .osm.pbf).
        #[arg(long)]
        region_id: Option<String>,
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
struct Files {
    /// Source OSM PBF snapshot, or features.sqlite for places.
    #[arg(long)]
    input: PathBuf,
    /// Destination file, replaced only on success.
    #[arg(long)]
    output: PathBuf,
}

fn main() -> Result<()> {
    let command = Command::parse();
    // Tilemaker requires a nonexistent destination with a .pmtiles suffix.
    let (files, filename) = match &command {
        Command::Validate {
            basemap,
            places,
            features,
        } => return validate::region(basemap, places, features),
        Command::Basemap { files, .. } | Command::Places { files, .. } => (files, "result.pmtiles"),
        Command::Features { files, .. } => (files, "result.sqlite"),
        Command::Export { files, .. } => (files, "result.jsonl"),
    };
    let Files { input, output } = files;
    if output.exists() {
        ensure!(
            input.canonicalize()? != output.canonicalize()?,
            "output would overwrite input"
        );
    }
    let dir = tempfile::tempdir_in(output.parent().unwrap_or(Path::new(".")))?;
    let temp = dir.path().join(filename);
    match &command {
        Command::Validate { .. } => unreachable!("validation has no output file"),
        Command::Places { max_zoom, .. } => places::write(input, &temp, *max_zoom)?,
        Command::Basemap {
            tilemaker,
            ocean,
            inland,
            cache,
            ..
        } => {
            let mask = if *inland || ocean.is_some() {
                ocean.clone()
            } else {
                cache.prepare(input, output, dir.path())?
            };
            basemap::write(input, &temp, tilemaker, mask.as_deref(), output)?;
        }
        Command::Features { region_id, .. } => {
            let region = region_id
                .as_deref()
                .or_else(|| {
                    let stem = input.file_stem()?.to_str()?;
                    Some(stem.strip_suffix(".osm").unwrap_or(stem))
                })
                .filter(|s| !s.trim().is_empty())
                .context("provide a nonempty --region-id")?;
            sqlite::write(input, &temp, region)
                .with_context(|| format!("compiling {}", input.display()))?;
        }
        Command::Export { all_features, .. } => {
            let mut out = BufWriter::new(std::fs::File::create(&temp)?);
            jsonl::write(input, &mut out, *all_features)
                .with_context(|| format!("reading {}", input.display()))?;
            out.flush()?;
        }
    }
    std::fs::File::options()
        .write(true)
        .open(&temp)?
        .sync_all()?;
    std::fs::rename(&temp, output)?;
    Ok(())
}
