use anyhow::{Context, Result, ensure};
use fast_mvt::{MvtGeometry, MvtLayerBuilder, MvtValueRef};
use pmtiles::{PmTilesWriter, TileCoord, TileId, TileType};
use rowan_features::{Category, FeatureId};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{
    Deserialize,
    de::value::{Error as DecodeError, StrDeserializer},
};
use serde_json::json;
use std::{collections::BTreeMap, f64::consts::PI, fs::File, io::BufWriter, path::Path};

const MIN_ZOOM: u8 = 12;
const EXTENT: f64 = 4096.;

// Suggested display zoom, independent of classification priority. The source
// makes points available earlier so profiles can promote selected categories.
fn rank(category: Category) -> Option<u8> {
    use Category::*;
    Some(match category {
        Airport | RailwayStation => 12,
        SubwayStation | Attraction | Castle => 13,
        RailwayHalt | Hospital | Museum | Theatre | Monument | Viewpoint | Stadium | Park => 14,
        Cafe | Restaurant | Pharmacy | Supermarket | Hotel | Hostel | GuestHouse | Cinema
        | ArtsCentre | FerryTerminal | BusStation | Fuel | CampSite | AlpineHut => 15,
        BusStop | TramStop | SubwayEntrance | Clinic | Doctors | Dentist | Bakery | FastFood
        | Bar | Pub | ConvenienceStore | PickupPoint | Garden | SportsCentre | SwimmingPool
        | PostOffice | Bank | Atm | Toilets | BicycleRental | BicycleShop | ChargingStation
        | Parking | CarRepair | CarWash => 16,
        Playground | Pitch | BicycleParking | BicycleRepairStation | ParkingEntrance | Shelter
        | Spring | PicnicSite => 17,
        Bench | PicnicTable | DrinkingWater => 18,
        _ => return None,
    })
}

struct Point {
    id: FeatureId,
    x: f64,
    y: f64,
    category: String,
    rank: u8,
    labels: Vec<(String, String)>,
}

impl Point {
    fn first_zoom(&self, max_zoom: u8) -> u8 {
        (self.rank - 2).clamp(MIN_ZOOM, max_zoom)
    }

    fn tile(&self, z: u8) -> Result<(TileId, i32, i32)> {
        let project = |value: f64| {
            let count = 1_u32 << z;
            let pos = value * count as f64;
            let index = (pos as u32).min(count - 1);
            (index, ((pos - index as f64) * EXTENT).round() as i32)
        };
        let (x, dx) = project(self.x);
        let (y, dy) = project(self.y);
        Ok((TileCoord::new(z, x, y)?.into(), dx, dy))
    }
}

fn labels(raw: &[u8], name: Option<String>) -> Result<Vec<(String, String)>> {
    let mut labels = Vec::new();
    let tags: BTreeMap<String, String> = serde_json::from_slice(raw)?;
    for (key, value) in tags {
        if let Some(locale) = crate::sqlite::name_locale(&key)
            && !value.is_empty()
            && name.as_ref() != Some(&value)
        {
            labels.push((format!("name_{locale}"), value));
        }
    }
    if let Some(name) = name.filter(|s| !s.is_empty()) {
        labels.push(("name".into(), name));
    }
    Ok(labels)
}

fn read_points(db: &Connection) -> Result<(Vec<Point>, [f64; 4])> {
    let dictionary: Option<Vec<u8>> = db
        .query_row(
            "SELECT value FROM metadata WHERE key='compression_dictionary'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut decoder = dictionary
        .as_deref()
        .map(zstd::bulk::Decompressor::with_dictionary)
        .transpose()?;
    let mut query = db.prepare(
        "SELECT p.id,p.lon_e7,p.lat_e7,p.category,p.name,t.codec,t.tags
         FROM places p LEFT JOIN features f ON f.id=p.id
         LEFT JOIN tag_sets t ON t.id=f.tag_set_id ORDER BY p.id",
    )?;
    let mut rows = query.query([])?;
    let mut points = Vec::new();
    let mut bounds = [180_f64, 90., -180., -90.];
    while let Some(row) = rows.next()? {
        let id = FeatureId::from_raw(row.get(0)?).context("invalid place ID")?;
        let category: String = row.get(3)?;
        let kind = Category::deserialize(StrDeserializer::<DecodeError>::new(&category))?;
        let Some(rank) = rank(kind) else { continue };
        let lon = row.get::<_, i32>(1)? as f64 / 1e7;
        let lat = row.get::<_, i32>(2)? as f64 / 1e7;
        bounds = [
            bounds[0].min(lon),
            bounds[1].min(lat),
            bounds[2].max(lon),
            bounds[3].max(lat),
        ];
        let raw = row.get_ref(6)?.as_blob()?;
        let decoded;
        let tags = match row.get::<_, i32>(5)? {
            0 => raw,
            1 => {
                decoded = decoder
                    .as_mut()
                    .context("missing compression dictionary")?
                    .decompress(raw, 32 * 1024 * 1024)?;
                &decoded
            }
            codec => anyhow::bail!("unsupported tag codec {codec}"),
        };
        points.push(Point {
            id,
            category,
            rank,
            labels: labels(tags, row.get(4)?)?,
            x: (lon + 180.) / 360.,
            y: ((1. - lat.to_radians().tan().asinh() / PI) / 2.).clamp(0., 1.),
        });
    }
    Ok((points, bounds))
}

pub fn write(input: &Path, output: &Path, max_zoom: u8) -> Result<()> {
    let mut db = Connection::open_with_flags(input, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction()?;
    let pragma = |key| tx.pragma_query_value(None, key, |r| r.get::<_, i32>(0));
    ensure!(
        pragma("application_id")? == 0x52574E50 && pragma("user_version")? == 2,
        "expected Rowan features.sqlite v2"
    );
    let metadata = |key: &str| {
        tx.query_row("SELECT value FROM metadata WHERE key=?", [key], |r| {
            r.get::<_, String>(0)
        })
    };
    let region = metadata("region_id")?;
    let build = metadata("build_id")?;
    let (points, [west, south, east, north]) = read_points(&tx)?;
    tx.commit()?;
    // PMTiles v3 requires a nonempty root directory.
    let min_zoom = points
        .iter()
        .map(|point| point.first_zoom(max_zoom))
        .min()
        .context("no displayable places in catalog")?;
    let mut fields = json!({"category":"String","rank":"Number","name":"String"});
    for point in &points {
        for (key, _) in &point.labels {
            if fields.get(key).is_none() {
                fields[key] = json!("String");
            }
        }
    }
    let metadata = json!({"name":"Rowan places","region_id":region,"build_id":build,
        "vector_layers":[{"id":"places","minzoom":min_zoom,"maxzoom":max_zoom,"fields":fields}]});
    let mut archive = PmTilesWriter::new(TileType::Mvt)
        .min_zoom(min_zoom)
        .max_zoom(max_zoom)
        .bounds(west, south, east, north)
        .center((west + east) / 2., (south + north) / 2.)
        .center_zoom(min_zoom)
        .metadata(metadata.to_string())
        .create(BufWriter::new(File::create(output)?))?;
    // Keep only one zoom's index and one encoded tile in memory. PMTiles
    // orders tiles by zoom and Hilbert index, not by XYZ coordinates.
    let mut index = Vec::new();
    for z in min_zoom..=max_zoom {
        index.clear();
        for point in &points {
            if z >= point.first_zoom(max_zoom) {
                let (id, x, y) = point.tile(z)?;
                index.push((id, x, y, point));
            }
        }
        index.sort_unstable_by_key(|(id, _, _, point)| (id.value(), point.id.raw()));
        for tile in index.chunk_by(|a, b| a.0 == b.0) {
            let mut layer = MvtLayerBuilder::new("places")?;
            for &(_, x, y, point) in tile {
                let mut feature = layer.feature(&MvtGeometry::Point((x, y).into()))?;
                feature.id(Some(point.id.raw() as u64));
                feature.tag_ref("category", MvtValueRef::String(&point.category))?;
                feature.tag_uint("rank", point.rank.into())?;
                for (key, value) in &point.labels {
                    feature.tag_ref(key, MvtValueRef::String(value))?;
                }
                layer = feature.end();
            }
            archive.add_tile(tile[0].0.into(), &layer.encode())?;
        }
    }
    archive.finalize()?;
    Ok(())
}
