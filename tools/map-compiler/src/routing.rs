//! Valhalla 3.9.3 graph tiles in its indexed, uncompressed tar format.
//! See scripts/valhalla_build_extract and valhalla/baldr/graphtileheader.h
//! at https://github.com/valhalla/valhalla/tree/3.9.3.
use anyhow::{Context, Result, ensure};
use byteorder::{LittleEndian as LE, ReadBytesExt, WriteBytesExt};
use serde_json::json;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
};

const VERSION: &str = "3.9.3";
const INDEX: &str = "index.bin";
// GraphTileHeader, NodeInfo, NodeTransition and DirectedEdge in Valhalla 3.9.3.
const HEADER: u64 = 272;
const NODE: u64 = 32;
const TRANSITION: u64 = 8;
const EDGE: u64 = 48;
const COLUMNS: [u32; 3] = [90, 360, 1440];
const TILE_MASK: u64 = (1 << 25) - 1;
const ID_MASK: u64 = (1 << 21) - 1;
const FERRY_USE: u64 = 41; // baldr::Use::kFerry

pub fn build(input: &Path, program: &Path, cache: &Path, output: &Path) -> Result<()> {
    let temp = tempfile::tempdir_in(output.parent().context("missing routing directory")?)?;
    let work = temp.path();
    let database = |name: &str| -> Result<PathBuf> {
        let path = cache.join(name);
        ensure!(
            path.is_file(),
            "missing Valhalla database: {}",
            path.display()
        );
        Ok(path.canonicalize()?)
    };
    let config = json!({
        "mjolnir":{
            "tile_dir":"tiles",
            "admin":database("admin.sqlite")?,
            "timezone":database("tz.sqlite")?,
            "data_processing":{"use_admin_db":true}
        },
        "logging":{"type":"std_out","level":"warn"}
    });
    fs::write(work.join("routing.json"), serde_json::to_vec(&config)?)?;
    let program = if program.components().count() > 1 {
        program
            .canonicalize()
            .with_context(|| format!("locating {}", program.display()))?
    } else {
        program.to_owned()
    };
    let status = Command::new(&program)
        .current_dir(work)
        .args(["-c", "routing.json"])
        .arg(input.canonicalize()?)
        .status()
        .with_context(|| format!("running {}", program.display()))?;
    ensure!(status.success(), "Valhalla tile build failed: {status}");
    pack(&work.join("tiles"), output)
}

fn collect(dir: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), paths)?;
        } else if entry.file_type()?.is_file()
            && entry.path().extension().is_some_and(|e| e == "gph")
        {
            paths.push(entry.path());
        }
    }
    Ok(())
}

fn tile_name(id: u32) -> Result<String> {
    let level = id & 7;
    let tile = id >> 3;
    let columns = *COLUMNS
        .get(level as usize)
        .context("unexpected routing level")?;
    ensure!(tile < columns * columns / 2, "invalid routing tile {id}");
    let prefix = if level == 2 {
        format!("2/{:03}", tile / 1_000_000)
    } else {
        level.to_string()
    };
    Ok(format!(
        "{prefix}/{:03}/{:03}.gph",
        tile / 1000 % 1000,
        tile % 1000
    ))
}

fn pack(dir: &Path, output: &Path) -> Result<()> {
    let mut paths = Vec::new();
    collect(dir, &mut paths)?;
    ensure!(!paths.is_empty(), "Valhalla generated no routing tiles");
    paths.sort_unstable();
    // Each index record is (absolute data offset, GraphId, tile length).
    // USTAR short paths give one 512-byte header per member, without PAX.
    let mut index = Vec::new();
    let mut offset = 512 + (paths.len() as u64 * 16).next_multiple_of(512);
    for path in &paths {
        let mut tile = File::open(path)?;
        let size = u32::try_from(tile.metadata()?.len())?;
        let id = (tile.read_u64::<LE>()? & TILE_MASK) as u32;
        ensure!(
            path.strip_prefix(dir)? == Path::new(&tile_name(id)?),
            "wrong routing tile path: {}",
            path.display()
        );
        index.write_u64::<LE>(offset + 512)?;
        index.write_u32::<LE>(id)?;
        index.write_u32::<LE>(size)?;
        offset += 512 + u64::from(size).next_multiple_of(512);
    }
    let mut archive = tar::Builder::new(BufWriter::new(File::create(output)?));
    let mut append = |name: &Path, size: u64, reader: &mut dyn Read| -> Result<()> {
        let mut header = tar::Header::new_ustar();
        header.set_mode(0o644);
        header.set_size(size);
        archive.append_data(&mut header, name, reader)?;
        Ok(())
    };
    append(Path::new(INDEX), index.len() as u64, &mut index.as_slice())?;
    for path in paths {
        let mut tile = File::open(&path)?;
        append(path.strip_prefix(dir)?, tile.metadata()?.len(), &mut tile)?;
    }
    archive.into_inner()?.flush()?;
    Ok(())
}

struct Tile {
    offset: u64,
    info: u64,
    info_size: u64,
    nodes: u64,
    edges: u64,
    transitions: u64,
    admins: u64,
    lon: f64,
    lat: f64,
}

fn header(mut file: impl Read, id: u32, size: u64, offset: u64) -> Result<Tile> {
    let mut bytes = [0u8; HEADER as usize];
    file.read_exact(&mut bytes)?;
    let word = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
    let int = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    ensure!(
        word(0) & ((1 << 46) - 1) == u64::from(id),
        "routing GraphId mismatch"
    );
    ensure!(
        bytes[16..32].split(|b| *b == 0).next() == Some(VERSION.as_bytes()),
        "expected Valhalla {VERSION}"
    );
    ensure!(u64::from(int(224)) == size, "routing tile length mismatch");
    let nodes = word(40) & ID_MASK;
    let edges = (word(40) >> 21) & ID_MASK;
    let transitions = word(48) & ((1 << 22) - 1);
    let admins = (word(72) >> 24) & 65535;
    let fixed = HEADER + nodes * NODE + transitions * TRANSITION + edges * EDGE;
    let offsets = [96, 100, 104, 108, 216, 224].map(|i| u64::from(int(i)));
    ensure!(
        fixed <= offsets[0] && offsets.is_sorted(),
        "invalid routing tile offsets"
    );
    Ok(Tile {
        offset,
        info: offset + offsets[2],
        info_size: offsets[3] - offsets[2],
        nodes,
        edges,
        transitions,
        admins,
        lon: f32::from_bits(int(8)).into(),
        lat: f32::from_bits(int(12)).into(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteLine {
    Street,
    Ferry,
    // All parts of a footway must collapse into the same z14 grid cell.
    Collapsed(u32, u32),
}

pub type Ways = HashMap<u64, RouteLine>;

// EdgeInfoInner, followed by NameInfo records, encoded shape and up to
// two extra high bytes of the OSM ID. Offsets are relative to EdgeInfo.
fn edge_info(bytes: &[u8], offset: usize) -> Result<(u64, &[u8])> {
    let mut record = bytes.get(offset..).context("invalid EdgeInfo offset")?;
    let low = record.read_u32::<LE>()?;
    let mid = record.read_u32::<LE>()? >> 24;
    let fields = record.read_u32::<LE>()?;
    let mut way = u64::from(low) | (u64::from(mid) << 32) | (u64::from(fields >> 20 & 255) << 40);
    let start = (fields & 15) as usize * 4;
    let end = start + (fields >> 4 & 65535) as usize;
    let extra = (fields >> 28 & 3) as usize;
    ensure!(
        extra <= 2 && end + extra <= record.len(),
        "invalid EdgeInfo length"
    );
    for (i, byte) in record[end..end + extra].iter().enumerate() {
        way |= u64::from(*byte) << (48 + i * 8);
    }
    Ok((way, &record[start..end]))
}

fn grid_cell(lon: f64, lat: f64) -> (u32, u32) {
    // Tilemaker truncates coordinates at extent 4096 on the z14 basemap.
    let scale = f64::from(4096 << 14);
    let y = lat.to_radians().tan().asinh() / std::f64::consts::PI;
    (
        ((lon + 180.) / 360. * scale) as u32,
        ((1. - y) / 2. * scale) as u32,
    )
}

pub fn validate(path: &Path, bounds: [f64; 4]) -> Result<Ways> {
    let input = File::open(path)?;
    let length = input.metadata()?.len();
    let max_tiles: u32 = COLUMNS.iter().map(|n| n * n / 2).sum();
    let mut archive = tar::Archive::new(input);
    let mut entries = archive.entries_with_seek()?;
    let mut first = entries.next().context("empty routing.tar")??;
    ensure!(
        first.header().entry_type().is_file()
            && first.path()?.as_ref() == Path::new(INDEX)
            && first.raw_file_position() == 512
            && first.size() > 0
            && first.size() % 16 == 0
            && first.size() / 16 <= u64::from(max_tiles),
        "invalid routing index.bin"
    );
    let mut index = Vec::new();
    first.read_to_end(&mut index)?;
    let mut end = 512 + (index.len() as u64).next_multiple_of(512);
    let mut index = index.as_slice();
    let mut tiles = HashMap::new();
    for entry in entries {
        let mut entry = entry?;
        ensure!(index.len() >= 16, "missing routing index.bin entry");
        let offset = index.read_u64::<LE>()?;
        let id = index.read_u32::<LE>()?;
        let size = u64::from(index.read_u32::<LE>()?);
        let name = tile_name(id)?;
        ensure!(
            entry.header().entry_type().is_file()
                && entry.path()?.as_ref() == Path::new(&name)
                && offset == end + 512
                && entry.raw_file_position() == offset
                && entry.size() == size,
            "routing index.bin mismatch for {name}"
        );
        end = offset + size.next_multiple_of(512);
        let tile =
            header(&mut entry, id, size, offset).with_context(|| format!("checking {name}"))?;
        ensure!(
            tiles.insert(id, tile).is_none(),
            "duplicate routing tile {name}"
        );
    }
    ensure!(index.is_empty(), "extra routing index.bin entries");
    ensure!(
        length == end + 1024,
        "truncated or trailing routing.tar data"
    );
    let mut file = BufReader::new(File::open(path)?);
    file.seek(SeekFrom::Start(end))?;
    let mut terminator = [0u8; 1024];
    file.read_exact(&mut terminator)?;
    ensure!(terminator == [0; 1024], "invalid routing.tar terminator");
    let mut covered = false;
    let [west, south, east, north] = bounds;
    let mut ways = Ways::new();
    for (&id, tile) in &tiles {
        file.seek(SeekFrom::Start(tile.info))?;
        let mut info = Vec::new();
        file.by_ref().take(tile.info_size).read_to_end(&mut info)?;
        file.seek(SeekFrom::Start(tile.offset + HEADER))?;
        let mut nodes = Vec::with_capacity(tile.nodes as usize);
        for _ in 0..tile.nodes {
            let coords = file.read_u64::<LE>()?;
            let links = file.read_u64::<LE>()?;
            let levels = file.read_u64::<LE>()?;
            file.read_u64::<LE>()?;
            let count = (links >> 21) & 127;
            ensure!(
                (links & ID_MASK) + count <= tile.edges
                    && (levels & ID_MASK) + ((levels >> 21) & 7) <= tile.transitions,
                "routing node references missing edges or transitions"
            );
            // Each offset stores six decimal places and a separate seventh digit.
            let degrees = |bits: u64| ((bits & 0x3fffff) * 10 + ((bits >> 22) & 15)) as f64 / 1e7;
            let lat = tile.lat + degrees(coords);
            let lon = tile.lon + degrees(coords >> 26);
            nodes.push(((links & ID_MASK) + count, grid_cell(lon, lat)));
            if (west..=east).contains(&lon) && (south..=north).contains(&lat) {
                let admin = (links >> 28) & 4095;
                ensure!(
                    admin > 0 && admin < tile.admins,
                    "missing routing admin at {lat},{lon}"
                );
                ensure!(
                    (links >> 40) & 511 != 0 || (levels >> 62) & 1 != 0,
                    "missing routing time zone at {lat},{lon}"
                );
                covered |= count > 0;
            }
        }
        // Check every cross-tile reference, including hierarchy transitions.
        let mut source = 0;
        for i in 0..tile.transitions + tile.edges {
            let end = file.read_u64::<LE>()?;
            let target = (end & TILE_MASK) as u32;
            let node = (end >> 25) & ID_MASK;
            ensure!(
                tiles.get(&target).is_some_and(|t| node < t.nodes),
                "missing routing node {target}/{node}"
            );
            if i < tile.transitions {
                continue;
            }
            let offset = file.read_u64::<LE>()? & ((1 << 25) - 1);
            let usage = file.read_u64::<LE>()? >> 40 & 63;
            let access = file.read_u64::<LE>()?;
            let length = file.read_u64::<LE>()? >> 32 & 0xffffff;
            let flags = file.read_u64::<LE>()?;
            // Shortcuts have no original way. Check car, foot and bicycle
            // access in both directions, including one-way roads.
            if flags & (1 << 60) != 0 || (access | (access >> 12)) & 7 == 0 {
                continue;
            }
            let (way, shape) = edge_info(&info, offset as usize)
                .with_context(|| format!("routing tile {id}, edge {}", i - tile.transitions))?;
            ensure!(way != 0, "missing OSM way in routing tile {id}");
            let mut line = if usage == FERRY_USE {
                RouteLine::Ferry
            } else {
                RouteLine::Street
            };
            // Valhalla rounds sub-metre lengths up to 1 m. Only use the
            // precise node positions if the shape has just two lat/lon pairs
            // (four terminating varint bytes), with no intermediate bends.
            if length == 1
                && target == id
                && line == RouteLine::Street
                && shape.iter().filter(|b| **b < 128).count() == 4
            {
                while source < nodes.len() && nodes[source].0 <= i - tile.transitions {
                    source += 1;
                }
                let (_, (x, y)) = *nodes.get(source).context("missing routing source node")?;
                if (x, y) == nodes[node as usize].1 {
                    line = RouteLine::Collapsed(x, y);
                }
            }
            let previous = ways.entry(way).or_insert(line);
            if *previous != line {
                ensure!(
                    *previous != RouteLine::Ferry && line != RouteLine::Ferry,
                    "inconsistent ferry classification for way/{way}"
                );
                *previous = RouteLine::Street;
            }
        }
    }
    ensure!(covered, "no routable nodes inside region bounds");
    ensure!(!ways.is_empty(), "no accessible routing ways");
    println!("Validated {} Valhalla tiles", tiles.len());
    Ok(ways)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_metadata_and_dangling_edges() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tiles = dir.path().join("tiles");
        let graph = dir.path().join("routing.tar");
        fs::create_dir_all(tiles.join("0/003"))?;
        let bounds = [30.318, 59.928, 30.324, 59.932];
        let original = include_bytes!("../tests/level0.gph");
        for (start, expected) in [
            (16, "Valhalla"),
            (HEADER + 8, "admin"),
            (HEADER + 2 * NODE, "missing routing node"),
        ] {
            let mut bytes = *original;
            bytes[start as usize..start as usize + 8].fill(0);
            fs::write(tiles.join("0/003/382.gph"), bytes)?;
            pack(&tiles, &graph)?;
            let error = validate(&graph, bounds).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{error:#}");
        }
        let mut bytes = *original;
        let offset = (HEADER + 2 * NODE + 8) as usize;
        bytes[offset..offset + 4].fill(255);
        fs::write(tiles.join("0/003/382.gph"), bytes)?;
        pack(&tiles, &graph)?;
        assert!(format!("{:#}", validate(&graph, bounds).unwrap_err()).contains("EdgeInfo"));
        Ok(())
    }
}
