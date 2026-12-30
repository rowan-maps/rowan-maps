use anyhow::{Context, Result, ensure};
use pmtiles::{PmTilesReader, TileType};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const CONFIG: &str = include_str!("../vendor/shortbread/config.json");
const SHORTBREAD: &str = include_str!("../vendor/shortbread/process.lua");
const PROFILE: &str = include_str!("../profiles/rowan.lua");

fn config(ocean: Option<&Path>) -> Result<Value> {
    let mut config: Value = serde_json::from_str(CONFIG)?;
    let settings = &mut config["settings"];
    settings["name"] = json!("Rowan Maps");
    settings["description"] = json!("Rowan Maps vector basemap");
    settings["include_ids"] = json!(true);
    settings["combine_below"] = json!(0);
    // The sample upstream tile URL points at Liechtenstein.
    settings["filemetadata"]
        .as_object_mut()
        .context("missing filemetadata")?
        .remove("tiles");

    let layers = config["layers"]
        .as_object_mut()
        .context("missing Shortbread layers")?;
    layers.remove("pois");
    layers.remove("public_transport");
    layers.insert("infrastructure".into(), json!({"minzoom":14,"maxzoom":14}));
    for key in ["ocean", "ocean-low"] {
        if let Some(path) = ocean {
            layers[key]["source"] = serde_json::to_value(path)?;
        } else {
            layers.remove(key);
        }
    }
    // Merged geometries only retain one source ID, which breaks selection.
    for layer in layers.values_mut() {
        let fields = layer
            .as_object_mut()
            .context("invalid layer configuration")?;
        fields.remove("combine_below");
        fields.insert("combine_points".into(), json!(false));
        fields.insert("combine_lines_below".into(), json!(0));
        fields.insert("combine_polygons_below".into(), json!(0));
    }
    Ok(config)
}

fn ocean_path(path: &Path, destination: &Path) -> Result<PathBuf> {
    ensure!(
        path.extension().is_some_and(|s| s == "shp"),
        "--ocean expects a .shp file"
    );
    for extension in ["shp", "shx", "dbf"] {
        let file = path.with_extension(extension);
        ensure!(
            file.is_file(),
            "missing shapefile component: {}",
            file.display()
        );
        if destination.exists() {
            ensure!(
                file.canonicalize()? != destination.canonicalize()?,
                "output would overwrite {}",
                file.display()
            );
        }
    }
    Ok(path.canonicalize()?)
}

pub fn write(
    input: &Path,
    temp: &Path,
    tilemaker: &Path,
    ocean: Option<&Path>,
    destination: &Path,
) -> Result<()> {
    let dir = temp.parent().context("missing working directory")?;
    let input = input
        .canonicalize()
        .with_context(|| format!("opening {}", input.display()))?;
    let ocean = ocean.map(|p| ocean_path(p, destination)).transpose()?;
    let config = config(ocean.as_deref())?;
    fs::write(dir.join("config.json"), serde_json::to_vec(&config)?)?;
    fs::write(dir.join("shortbread.lua"), SHORTBREAD)?;
    fs::write(dir.join("rowan.lua"), PROFILE)?;

    // Resolve explicit paths before changing the child's working directory.
    let program = if tilemaker.components().count() > 1 {
        tilemaker
            .canonicalize()
            .with_context(|| format!("locating Tilemaker at {}", tilemaker.display()))?
    } else {
        tilemaker.to_owned()
    };
    let status = Command::new(&program)
        .current_dir(dir)
        .arg("--input")
        .arg(input)
        .args([
            "--config",
            "config.json",
            "--process",
            "rowan.lua",
            "--output",
        ])
        .arg(temp.file_name().context("missing temporary filename")?)
        .status()
        .with_context(|| {
            format!(
                "starting {} (install Tilemaker or specify --tilemaker)",
                program.display()
            )
        })?;
    ensure!(status.success(), "Tilemaker exited with {status}");
    validate(temp, ocean.is_some()).context("invalid Tilemaker output")
}

fn validate(path: &Path, coastal: bool) -> Result<()> {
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
    let metadata: Value = serde_json::from_str(&archive.get_metadata()?)?;
    let layers = metadata["vector_layers"]
        .as_array()
        .context("missing vector_layers")?;
    // Tilemaker may silently skip a shapefile it cannot read. Empty layers
    // remain in vector_layers but have no fields.
    let mut has_ocean = false;
    for layer in layers {
        let id = layer["id"].as_str().context("missing layer name")?;
        ensure!(
            !matches!(id, "pois" | "public_transport"),
            "unexpected point layer: {id}"
        );
        let fields = layer["fields"]
            .as_object()
            .context("missing layer fields")?;
        if id == "ocean" {
            has_ocean = !fields.is_empty();
        } else if !fields.is_empty() {
            ensure!(
                fields.get("osm_type") == Some(&json!("String")),
                "missing osm_type in {id}"
            );
        }
    }
    ensure!(
        !coastal || has_ocean,
        "no ocean features; check the regional mask or use --inland"
    );
    Ok(())
}
