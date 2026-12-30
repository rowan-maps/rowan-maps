use super::*;
use geo::{Area, Polygon};
use std::io::Write;

#[test]
fn clips_water_around_an_island_and_skips_inland_regions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("world.shp");
    let mask = dir.path().join("sea.shp");
    let square = |a, b| Rect::new((a, a), (b, b)).to_polygon().into_inner().0;
    let water = Polygon::new(square(0., 10.), vec![square(3., 4.)]);
    let remote = Polygon::new(square(-10., -5.), vec![]);
    shapefile::ShapeWriter::from_path(&source)?.write_shapes(&[
        shapefile::Polygon::from(remote),
        shapefile::Polygon::from(water),
    ])?;
    assert!(!clip(&source, Rect::new((11., 11.), (12., 12.)), &mask)?);
    assert!(clip(&source, Rect::new((2., 2.), (5., 5.)), &mask)?);
    let shapes = shapefile::read_shapes_as::<_, shapefile::Polygon>(&mask)?;
    assert_eq!(shapes.len(), 1);
    let area = MultiPolygon::try_from(shapes.into_iter().next().unwrap())?.unsigned_area();
    assert!((area - 8.).abs() < 1e-6);
    Ok(())
}

#[test]
fn installed_geometry_is_reused_offline_for_pbf_bounds() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("world.shp");
    let water = Rect::new((30., 59.), (31., 60.)).to_polygon();
    shapefile::ShapeWriter::from_path(&source)?.write_shapes(&[shapefile::Polygon::from(water)])?;
    let mut zip = zip::ZipWriter::new(tempfile::tempfile()?);
    zip.start_file(MEMBER, zip::write::SimpleFileOptions::default())?;
    io::copy(&mut File::open(source)?, &mut zip)?;
    install(zip.finish()?, &dir.path().join(CACHE_FILE))?;
    let cache = Cache {
        cache_dir: Some(dir.path().into()),
        offline: true,
        refresh_ocean: false,
    };
    let mask = cache
        .prepare(
            Path::new("tests/basemap.osm.pbf"),
            &dir.path().join("map"),
            dir.path(),
        )?
        .unwrap();
    let reader = shapefile::Reader::from_path(mask)?;
    let bbox = &reader.header().bbox;
    assert!((bbox.min.x - 30.318).abs() < 1e-7 && (bbox.max.y - 59.932).abs() < 1e-7);
    Ok(())
}

#[test]
fn invalid_refresh_preserves_cache() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = dir.path().join("water.shp");
    fs::write(&cache, b"previous")?;
    let mut zip = zip::ZipWriter::new(tempfile::tempfile()?);
    zip.start_file(MEMBER, zip::write::SimpleFileOptions::default())?;
    // A readable record with an interior ring but no exterior cannot be clipped.
    let ring = shapefile::PolygonRing::Inner(vec![
        shapefile::Point::new(0., 0.),
        shapefile::Point::new(1., 0.),
        shapefile::Point::new(1., 1.),
        shapefile::Point::new(0., 0.),
    ]);
    let mut bytes = io::Cursor::new(Vec::new());
    shapefile::ShapeWriter::new(&mut bytes).write_shapes(&[shapefile::Polygon::new(ring)])?;
    zip.write_all(bytes.get_ref())?;
    assert!(install(zip.finish()?, &cache).is_err());
    assert_eq!(fs::read(cache)?, b"previous");
    Ok(())
}
