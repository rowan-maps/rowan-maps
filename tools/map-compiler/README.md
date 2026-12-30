# Rowan map compiler

The first stage extracts places from a current OpenStreetMap PBF snapshot. Run from the repository root with Rust 1.90 or later:

```sh
mkdir -p data
curl -fL https://download.bbbike.org/osm/bbbike/SanktPetersburg/SanktPetersburg.osm.pbf -o data/spb.osm.pbf
cargo run --locked --release -p map-compiler -- --input data/spb.osm.pbf --output data/places.jsonl
```

The output is an intermediate JSON Lines file, not a mobile map. Each line contains the source type and ID, optional OSM version, representative coordinates in degrees × 10⁷, ordered categories and all original tags. Use `(osm_type, osm_id)` as the identity. The first category is primary. A missing version is `null`, not an inferred edit version.

The importer reads the snapshot three times: relations, ways, then nodes. It retains geometry dependencies for matching areas rather than loading every node into memory. Keep the input unchanged during import. The output directory must exist. A failed read leaves an existing export intact.

Only supported categories are imported. Nodes, closed ways and `multipolygon` or `boundary` relations with way rings are supported. An empty ring role is treated as outer. Nested relation rings, incomplete geometry and invalid polygons are reported on stderr and skipped. The source bounding box, if present, applies to the final display point. Display points do not preserve editable polygon geometry. Separate OSM elements are never merged by name or location.

Run `cargo test --locked --workspace` to exercise the importer. The tiny synthetic PBF fixture includes three different element types numbered 10, a split outer ring with a reversed segment, a courtyard, an incomplete relation, an open way and an explicit `area=no`.

The example extract is provided by [BBBike](https://extract.bbbike.org/). Map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), ODbL 1.0.
