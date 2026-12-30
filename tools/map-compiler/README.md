# Rowan map compiler

The compiler extracts places from a current OpenStreetMap PBF snapshot. Run from the repository root with Rust 1.90 or later:

```sh
mkdir -p data
curl -fL https://download.bbbike.org/osm/bbbike/SanktPetersburg/SanktPetersburg.osm.pbf -o data/spb.osm.pbf
cargo run --locked --release -p map-compiler -- --input data/spb.osm.pbf --output data/places.sqlite --region-id ru-saint-petersburg
```

An output path ending in `.sqlite` selects the SQLite writer. `--region-id` defaults to the input filename without `.osm.pbf`. For a readable export, use `--output data/places.jsonl` without `--region-id`. Both formats contain the source identity, optional OSM version, representative coordinates in degrees × 10⁷, ordered categories and all original tags.

## Features and places

The default catalog includes destinations and amenities such as bicycle parking, drinking water, benches, charging stations and campsites. A feature can have both catalog and non-catalog categories: a café in a building keeps `building` in its tags but only `cafe` in its list of place categories. Access restrictions are preserved as tags. Inclusion in the catalog does not imply public access or visibility in every map style.

To inspect source features independently of the catalog, use:

```sh
cargo run --locked --release -p map-compiler -- --input data/spb.osm.pbf --output data/features.jsonl --all-features
```

This single-pass metadata export includes tagged nodes, tagged ways and `multipolygon` or `boundary` relations from the entire extract. It retains objects that cross the region boundary, objects with no recognized category (`categories: []`) and metadata from incomplete areas. `geometry_type` is inferred from the source element, closure and tags, without validating or assembling polygons. Only nodes include coordinates. The file does not contain editable topology. `--all-features` requires `.jsonl` and cannot be combined with `--region-id`.

## SQLite format

The [schema](src/sqlite/schema.sql) uses `application_id = 0x52574E50` (`RWNP`) and `user_version = 1`. Open the completed file read-only. The compiler builds a temporary database beside the destination, compacts it and checks integrity and foreign keys before replacing the output.

- `metadata` identifies the region, build UUID, compiler and classification versions. `osm_timestamp` is the PBF replication timestamp in Unix seconds when available. The optional `compression_dictionary` is a binary Zstandard dictionary shared by this build.
- `places.id` encodes `4 * osm_id + kind` (node 0, way 1, relation 2). The compiler rejects IDs that would exceed the exact integer range of JavaScript. `category` is the primary category and `name` is the unmodified `name` tag, or `NULL` if absent.
- `places.tags` is a UTF-8 JSON object (`codec = 0`) or a Zstandard frame containing that JSON (`codec = 1`). Decode the latter using this database's dictionary. Small extracts skip training; individual records remain raw if compression does not reduce their size.
- `extra_categories` stores additional categories in rank order, starting at 1.
- `search_names` indexes normalized names, aliases, brands and operators. Use `rowan_features::search_key` to normalize queries. A single key may refer to many places.

## Catalog import behavior

The importer reads the snapshot three times: relations, ways, then nodes. It retains geometry dependencies for matching areas rather than loading every node into memory. Keep the input unchanged during import. The output directory must exist. A failed read leaves an existing export intact.

Only supported categories are imported. Nodes, closed ways and `multipolygon` or `boundary` relations with way rings are supported. An empty ring role is treated as outer. Nested relation rings, incomplete geometry and invalid polygons are reported on stderr and skipped. The source bounding box, if present, applies to the final display point. Display points do not preserve editable polygon geometry. Separate OSM elements are never merged by name or location.

Run `cargo test --locked --workspace` to exercise the importer. The tiny synthetic PBF fixture includes three different element types numbered 10, a split outer ring with a reversed segment, a courtyard, an incomplete relation, an open way and an explicit `area=no`.

The example extract is provided by [BBBike](https://extract.bbbike.org/). Map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), ODbL 1.0.
