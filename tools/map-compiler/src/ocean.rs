use anyhow::{Context, Result, ensure};
use byteorder::{BigEndian, LittleEndian, ReadBytesExt};
use geo::{BooleanOps, Intersects, MultiPolygon, Rect};
use shapefile::{ReadableShape, ShapeReader, ShapeType, dbase};
use std::{
    fs::{self, File},
    io::{self, BufReader, Seek},
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(test)]
mod tests;

const URL: &str = "https://osmdata.openstreetmap.de/download/water-polygons-split-4326.zip";
const MEMBER: &str = "water-polygons-split-4326/water_polygons.shp";
const CACHE_FILE: &str = "water-polygons-split-4326.shp";

#[derive(clap::Args)]
pub struct Cache {
    /// Directory for global water polygons (default: .rowan-cache beside the output).
    #[arg(long)]
    cache_dir: Option<PathBuf>,
    /// Fail instead of downloading missing water polygons.
    #[arg(long)]
    offline: bool,
    /// Download a new copy even when cached water polygons exist.
    #[arg(long, conflicts_with_all = ["offline", "inland", "ocean"])]
    refresh_ocean: bool,
}

impl Cache {
    pub fn directory(&self, output: &Path) -> PathBuf {
        self.cache_dir
            .clone()
            .unwrap_or_else(|| output.with_file_name(".rowan-cache"))
    }

    pub fn prepare(&self, input: &Path, output: &Path, work: &Path) -> Result<Option<PathBuf>> {
        let region = bounds(input)?;
        let dir = self.directory(output);
        // Creating a nested cache would publish an unfinished region directory.
        let destination = work
            .canonicalize()?
            .with_file_name(output.file_name().context("missing output filename")?);
        let absolute = std::path::absolute(&dir)?;
        for parent in absolute.ancestors() {
            if parent.try_exists()? {
                let resolved = parent.canonicalize()?.join(absolute.strip_prefix(parent)?);
                ensure!(
                    !resolved.starts_with(&destination),
                    "keep the ocean cache outside the output directory"
                );
                break;
            }
        }
        let source = dir.join(CACHE_FILE);
        let cached = source.try_exists()?;
        ensure!(
            cached || !self.offline,
            "missing {} in offline mode",
            source.display()
        );
        fs::create_dir_all(&dir)?;
        let cache_path = if cached {
            source.canonicalize()?
        } else {
            dir.canonicalize()?.join(CACHE_FILE)
        };
        ensure!(
            cache_path != destination && cache_path != input.canonicalize()?,
            "ocean cache must differ from input and output"
        );
        if !cached || self.refresh_ocean {
            eprintln!("Downloading {URL} (about 900 MB)");
            let mut response = ureq::get(URL)
                .config()
                .https_only(true)
                .timeout_connect(Some(Duration::from_secs(30)))
                .timeout_per_read(Some(Duration::from_secs(120)))
                .build()
                .call()
                .context("downloading water polygons")?;
            let mut archive = tempfile::tempfile_in(&dir)?;
            io::copy(&mut response.body_mut().as_reader(), &mut archive)?;
            install(archive, &source).context("installing water polygons")?;
        }
        let mask = work.join("ocean.shp");
        let coastal = clip(&source, region, &mask).with_context(|| {
            format!(
                "clipping {} (use --refresh-ocean to replace a damaged cache)",
                source.display()
            )
        })?;
        Ok(coastal.then_some(mask))
    }
}

fn bounds(input: &Path) -> Result<Rect> {
    let header = osmpbf::BlobReader::from_path(input)?
        .next()
        .context("empty PBF")??
        .to_headerblock()?;
    let b = header
        .bbox()
        .context("PBF has no bounds; provide --ocean or --inland")?;
    ensure!(
        -180. <= b.left
            && b.left < b.right
            && b.right <= 180.
            && -90. <= b.bottom
            && b.bottom < b.top
            && b.top <= 90.,
        "invalid PBF bounds"
    );
    Ok(Rect::new((b.left, b.bottom), (b.right, b.top)))
}

fn install(archive: File, source: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(BufReader::new(archive))?;
    let mut entry = zip.by_name(MEMBER)?;
    let mut staged =
        tempfile::NamedTempFile::new_in(source.parent().context("missing cache directory")?)?;
    ensure!(
        io::copy(&mut entry, staged.as_file_mut())? == entry.size(),
        "incomplete ocean download"
    );
    staged.rewind()?;
    let mut reader = ShapeReader::new(BufReader::new(staged.as_file()))?;
    check_header(reader.header(), entry.size())?;
    // Validate every record once before replacing a working cache.
    for shape in reader.iter_shapes_as::<shapefile::Polygon>() {
        MultiPolygon::try_from(shape?)?;
    }
    staged.as_file().sync_all()?;
    staged.persist(source)?;
    Ok(())
}

fn check_header(header: &shapefile::header::Header, size: u64) -> Result<()> {
    ensure!(
        header.shape_type == ShapeType::Polygon
            && header.file_length > 50
            && header.file_length as u64 * 2 == size,
        "invalid ocean shapefile"
    );
    Ok(())
}

fn clip(source: &Path, region: Rect, mask: &Path) -> Result<bool> {
    let mut reader = BufReader::new(File::open(source)?);
    let size = reader.get_ref().metadata()?.len();
    check_header(&shapefile::header::Header::read_from(&mut reader)?, size)?;
    let boundary = region.to_polygon();
    let table = dbase::TableWriterBuilder::new()
        .add_logical_field("water".try_into().expect("valid DBF field"));
    let mut writer = shapefile::Writer::from_path(mask, table)?;
    let mut coastal = false;
    let mut record = dbase::Record::default();
    record.insert("water".into(), dbase::FieldValue::Logical(Some(true)));
    // ESRI polygon records start with an 8-byte big-endian record header,
    // then a little-endian shape type and XY bounds. Skip distant records
    // without decoding the world's coordinates on every regional build.
    let mut next = reader.stream_position()?;
    while next < size {
        let _number = reader.read_u32::<BigEndian>()?;
        let bytes = reader
            .read_i32::<BigEndian>()?
            .checked_mul(2)
            .context("oversized ocean record")?;
        let start = next + 8;
        ensure!(
            bytes >= 44 && bytes as u64 <= size - start,
            "invalid ocean record length"
        );
        next = start + bytes as u64;
        ensure!(
            ShapeType::from(reader.read_i32::<LittleEndian>()?) == Some(ShapeType::Polygon),
            "expected ocean polygon"
        );
        let mut point = || -> io::Result<_> {
            Ok((
                reader.read_f64::<LittleEndian>()?,
                reader.read_f64::<LittleEndian>()?,
            ))
        };
        if !region.intersects(&Rect::new(point()?, point()?)) {
            reader.seek_relative(i64::from(bytes) - 36)?;
            continue;
        }
        reader.seek_relative(-36)?;
        let shape = shapefile::Polygon::read_from(&mut reader, bytes)?;
        ensure!(reader.stream_position()? == next, "invalid polygon size");
        let water = MultiPolygon::try_from(shape)?.intersection(&boundary);
        for polygon in water {
            writer.write_shape_and_record(&shapefile::Polygon::from(polygon), &record)?;
            coastal = true;
        }
    }
    Ok(coastal)
}
