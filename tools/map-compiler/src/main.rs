mod features;
mod geometry;
mod import;
mod jsonl;
mod sqlite;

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
    /// Source OSM PBF snapshot.
    #[arg(long)]
    input: PathBuf,
    /// Destination file, replaced only on success.
    #[arg(long)]
    output: PathBuf,
}

fn main() -> Result<()> {
    let command = Command::parse();
    let files = match &command {
        Command::Features { files, .. } | Command::Export { files, .. } => files,
    };
    let Files { input, output } = files;
    if output.exists() {
        ensure!(
            input.canonicalize()? != output.canonicalize()?,
            "output would overwrite input"
        );
    }
    let temp = tempfile::NamedTempFile::new_in(output.parent().unwrap_or(Path::new(".")))?;
    match &command {
        Command::Features { region_id, .. } => {
            let region = region_id
                .as_deref()
                .or_else(|| {
                    let stem = input.file_stem()?.to_str()?;
                    Some(stem.strip_suffix(".osm").unwrap_or(stem))
                })
                .filter(|s| !s.trim().is_empty())
                .context("provide a nonempty --region-id")?;
            sqlite::write(input, temp.path(), region)
                .with_context(|| format!("compiling {}", input.display()))?;
        }
        Command::Export { all_features, .. } => {
            let mut out = BufWriter::new(temp.as_file());
            jsonl::write(input, &mut out, *all_features)
                .with_context(|| format!("reading {}", input.display()))?;
            out.flush()?;
        }
    }
    temp.as_file().sync_all()?;
    temp.persist(output)?;
    Ok(())
}
