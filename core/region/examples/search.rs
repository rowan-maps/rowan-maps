//! Search by name, category or both from the center of an installed region.
use anyhow::{Context, Result};
use rowan_features::Position;
use rowan_region::Region;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let directory = args
        .next()
        .context("usage: search <region directory> <query>")?;
    let query = args.collect::<Vec<_>>().join(" ");
    anyhow::ensure!(!query.trim().is_empty(), "provide a search query");
    let mut region = Region::open(directory)?;
    let [west, south, east, north] = region.manifest().bounds;
    let center = Position {
        lon_e7: ((west + east) * 0.5e7).round() as i32,
        lat_e7: ((south + north) * 0.5e7).round() as i32,
    };
    for hit in region.search(&query, center, 10)? {
        println!(
            "{}\t{:?}\t{} m\t{}",
            hit.name.as_deref().unwrap_or(&hit.matched_key),
            hit.category,
            hit.distance_m,
            hit.feature_id.raw()
        );
    }
    Ok(())
}
