# Rowan map compiler

The compiler builds a complete offline region from an OpenStreetMap PBF snapshot. Run from the repository root with Rust 1.90 or later, [Tilemaker](#vector-basemap) and [Valhalla 3.9.3](#routing-graph). The first automatic coastline download needs about 2.1 GiB of working space.

## Build a region

Prepare the [routing databases](#routing-graph) in `data/.rowan-cache` first.

```sh
mkdir -p data
curl -fL https://download.bbbike.org/osm/bbbike/SanktPetersburg/SanktPetersburg.osm.pbf -o data/spb.osm.pbf
cargo run --locked --release -p map-compiler -- build --input data/spb.osm.pbf --output data/ru-saint-petersburg --region-id ru-saint-petersburg
cargo run --locked --release -p map-compiler -- validate --region data/ru-saint-petersburg
```

Use an existing parent directory and a new output name. `build` stages the files together, validates them and publishes the directory with a single rename. Existing destinations are refused. Keep the PBF unchanged throughout the build. The command accepts the [basemap options](#vector-basemap) and [places zoom setting](#place-tiles). `--region-id` defaults to the input filename without `.osm.pbf`.

The resulting folder is portable. Distribute and install these five files together:

- `basemap.pmtiles` — geometry and labels.
- `places.pmtiles` — interactive place markers.
- `features.sqlite` — original tags, searchable place catalog and address index.
- `routing.tar` — indexed Valhalla road graph for driving, cycling and walking.
- `manifest.json` — format version 2, `region_id`, `build_id`, `compiler_version`, optional `osm_timestamp` in Unix seconds, `bounds` in WGS84 `[west, south, east, north]` order and a `files` object keyed by the four artifact filenames. Each entry contains `size_bytes` and a lowercase hexadecimal `sha256`.

For individual outputs use `basemap`, `places`, `features` or `export`. The subcommand selects the output format regardless of the filename.

## Routing graph

`build` runs [Valhalla 3.9.3](https://github.com/valhalla/valhalla/tree/3.9.3) on the same PBF as the map. Install `valhalla_build_tiles` on `PATH` or pass `--valhalla /path/to/valhalla_build_tiles`. The compiler packs the tiles into an uncompressed USTAR archive with Valhalla's `index.bin` first, for direct access without extracting files on the device.

Two build-time databases are required in `--cache-dir` (default `.rowan-cache` beside the output). Prepare them once using Valhalla's tools. Use a PBF containing complete [administrative boundaries](https://github.com/valhalla/valhalla/blob/3.9.3/docs/docs/contributing/data/admins.md) covering the input; city extracts often omit the enclosing country. `valhalla_build_timezones` downloads the timezone polygons and requires SpatiaLite tools.

```sh
mkdir -p data/.rowan-cache
valhalla_build_config --mjolnir-admin "$PWD/data/.rowan-cache/admin.sqlite" > data/admin-config.json
valhalla_build_admins -c data/admin-config.json /path/to/complete-boundaries.osm.pbf
valhalla_build_timezones > data/.rowan-cache/tz.sqlite
```

The databases stay on the build host. `--offline` works with a populated cache. To run the external integration test, set `TILEMAKER`, `VALHALLA_BUILD_TILES` and `VALHALLA_CACHE` to absolute paths and run `cargo test --locked -p map-compiler --test build -- --include-ignored`. The two `.gph` test fixtures were built from `tests/basemap.osm.pbf` using Valhalla 3.9.3.

## Address index

New v2 catalogs include `address_index_version=1` in `metadata`. Older catalogs without this extension remain valid. `street_fts` indexes normalized names by `streets.id`. Each ID represents a spelling, so the same name can refer to roads in several towns. `street_segments` retains individual named highway ways and a point halfway along each way.

`addresses` is keyed by street ID, normalized house number and source feature ID. Nodes use their original coordinates; areas use an interior point. An address can use `addr:place` when `addr:street` is absent, even without a matching road. `localities` records explicit `addr:city` values. Semicolon-separated numbers are indexed separately. Read the original tags for display. Address records alone do not generate POI markers.

Catalogs with `place_address_version=1` also have `place_addresses`, keyed by street and place IDs. A null `building_id` means the place supplies its own `addr:street` or `addr:place`. Otherwise `building_id` identifies the source of a weaker search hint. The compiler tests eligible business and venue anchors against numbered building polygons, excluding boundaries and courtyard holes. Conflicting street names or house numbers suppress inference. A place with its own house number or full address does not inherit a street. Original OSM tags remain authoritative.

## Region validation

`build` and `validate --region` require each source way accessible to cars, bicycles or pedestrians in the graph to appear as a line in `streets` or, for ferries, `ferries` at the highest basemap zoom. Failures list example OSM way IDs. Corridors, elevators, ladders and footways that collapse into a single z14 grid cell are counted separately. This checks way identities, not individual segments or visibility at every scale. The reverse is intentionally not required: the map can show closed roads.

`validate --region <directory>` checks the manifest version, file sizes, SHA-256 digests and metadata. For v2 it also checks the routing index, tile versions and offsets, node references and in-region administrative and timezone coverage. Existing v1 regions remain readable without a graph. Both versions also run the checks of the standalone three-file command:

```sh
cargo run --locked --release -p map-compiler -- validate --features data/features.sqlite --basemap data/basemap.pmtiles --places data/places.pmtiles
```

`validate` opens the three files read-only, checks SQLite integrity and foreign keys, and decodes every tag set and addressed vector tile. It resolves basemap IDs using `osm_type` except for the external ocean mask. It checks the places archive bounds and verifies coverage, uniqueness, tile coordinates, category, display rank and labels against the catalog at each source zoom. A failed check exits with a nonzero status.

The places archive must match the database's `region_id` and `build_id`. The basemap has no build ID: valid references alone cannot prove that it came from the exact same snapshot.

After installation, use [`rowan-region`](../../core/region/src/lib.rs) for on-demand feature lookups. `Region::open` checks file sizes, headers and build metadata. It skips full-file hashing and tile scans, so validate the package before installing it. A reader keeps one read-only SQLite snapshot; install updates in a new directory and open a new reader.

## Place tiles

```sh
cargo run --locked --release -p map-compiler -- places --input data/features.sqlite --output data/places.pmtiles
```

`places` reads a Rowan v2 catalog without reopening the PBF or invoking Tilemaker. The PMTiles archive carries the database's `region_id` and `build_id`. Its single `places` layer uses the packed Rowan feature ID directly as the MVT ID. Each point has a primary `category`, a numeric `rank`, and optional `name` and `name_<locale>` labels. Additional categories and full tags remain in SQLite.

`rank` is the suggested display zoom (12–18), independent of classification priority. For example, cafés have rank 15 and benches 18. Source tiles start no earlier than z12 and include points two zoom levels before their suggested zoom where possible. The highest source zoom always contains all displayable places. The client can overzoom and adjust visibility by profile.

`--max-zoom` accepts 14 (default), 15 or 16. Higher values spread points across smaller tiles at the cost of a larger archive. If there are no displayable places, the command fails without replacing the destination because PMTiles v3 requires a nonempty directory.

## Vector basemap

`basemap` and `build` need [Tilemaker](https://github.com/systemed/tilemaker/tree/aaa9f89e00999c5708fe0122734ef2588cddf93e). The linked revision is the tested reference build. Install it on `PATH` or pass `--tilemaker /path/to/tilemaker`. The compiler embeds a [pinned Shortbread profile](vendor/shortbread/README.md) and a [Rowan overlay](profiles/rowan.lua); no extra profile download is needed.

```sh
cargo run --locked --release -p map-compiler -- basemap --input data/spb.osm.pbf --output data/basemap.pmtiles
```

The first build downloads [OSM Water Polygons](https://osmdata.openstreetmap.de/data/water-polygons.html) (© OpenStreetMap contributors, [ODbL](https://osmdata.openstreetmap.de/info/license.html)). Allow about 2.1 GiB for the ZIP and extracted geometry, plus space for the map. Only the geometry (about 1.2 GiB) stays in `.rowan-cache` beside the output. The compiler clips it to the PBF header bounds and omits the ocean layer when no water intersects the region. Rivers and lakes come from the PBF.

- Use `--cache-dir <directory>` to share the same source across output directories.
- Subsequent builds reuse the cache without network access. `--offline` also prevents downloads on a cache miss.
- Use `--refresh-ocean` to download a new snapshot. The compiler validates the replacement before switching to it.
- To bypass automatic preparation, use `--inland` for landlocked regions or `--ocean data/sea.shp` for a regional WGS84 polygon shapefile with matching `.shx` and `.dbf` files. These overrides also work for PBF files without declared bounds.

The archive contains MVT geometry and labels at zooms 0–14. The `infrastructure` layer includes fences and power lines at z14. Separate `pois` and `public_transport` symbols are intentionally excluded. For OSM objects, resolve the native MVT ID together with `osm_type` (`node`, `way`, `relation`) to a Rowan feature ID. The external `ocean` mask has no OSM identity.

Labels retain `name` and nonempty `name_<locale>` translations that differ from `name`, including script variants such as `name_zh-Hant`. Language choice and fallback belong to the client. Before replacing the destination the compiler checks the archive header, root directory and layer metadata. This is not a full scan of all tile features.

To run the optional integration test against a real binary, use `TILEMAKER=/absolute/path/to/tilemaker cargo test --locked -p map-compiler --test basemap -- --include-ignored`. The synthetic fixture includes a multilingual road crossing a tile boundary, a fence, a building with an address and a café, and standalone POI and station nodes.

## Features and places

```sh
cargo run --locked --release -p map-compiler -- features --input data/spb.osm.pbf --output data/features.sqlite --region-id ru-saint-petersburg
```

The default catalog includes destinations and amenities such as bicycle parking, drinking water, benches, charging stations and campsites. A feature can have both catalog and non-catalog categories: a café in a building keeps `building` in its tags but only `cafe` in its list of place categories. Access restrictions are preserved as tags. Inclusion in the catalog does not imply public access or visibility in every map style.

Buildings with a name but no other place category get a search-only `building` entry. Names include translations, aliases, `building:name` and `addr:housename`. A street and house number alone do not qualify. These entries do not generate POI tiles. Rebuild older maps to include their search positions. Russian names starting with `Бизнес-центр` or `БЦ` can be found with either prefix.

To inspect catalog entries or source features independently, run:

```sh
cargo run --locked --release -p map-compiler -- export --input data/spb.osm.pbf --output data/places.jsonl
cargo run --locked --release -p map-compiler -- export --all-features --input data/spb.osm.pbf --output data/features.jsonl
```

By default, `export` writes one row per place with a display point and ordered categories. `export --all-features` instead includes tagged nodes, tagged ways and `multipolygon` or `boundary` relations from the entire extract. It retains objects that cross the region boundary, objects with no recognized category (`categories: []`) and metadata from incomplete areas. `geometry_type` is inferred from the source element, closure and tags, without validating or assembling polygons. Only nodes include coordinates. The file does not contain editable topology.

## Offline search

`rowan_region::Region::search(query, center, limit)` matches word prefixes in any order within a single name or alias. It requires at least two letters or digits across the query. Case, whitespace and Russian `ё`/`е` are normalized. For example, `гос эрм`, `эрм гос` and `Hermitage` can all find the State Hermitage Museum. The input is plain text, not an FTS query.

The reader also recognizes complete Russian and English [category phrases](../../core/region/src/search/categories.rs) independently of the map and interface language. `кофе` and `coffee shop` find nearby cafés, including bakeries with a secondary café category. `поесть` includes restaurants and fast food too. For a category alone, matching places come first in distance order, including places without names.

Put a category before or after a name, brand or operator: `банкомат сбер`, `кафе север` or `север кафе`. The reader also searches the entire query as a name so that `Русский музей` can match the landmark directly.

Search also tries Russian/English keyboard swaps, Latin spellings of Russian words and up to four spelling alternatives. One word of 4–32 letters can have one insertion, deletion, substitution or adjacent transposition, including in an unfinished prefix. For example, `эрмтиаж`, `ermitazh` and `'hvbnf;` can all find the Hermitage. The reader builds a compact word dictionary from the installed catalog and category phrases on first use and reuses it until the region closes.

The first literal result stays first. If a query shorter than four letters or digits already has results, they stand alone. For an exact leading name, alias or category, suggestions follow all literal matches. Otherwise, suggestions compete on relevance, correction cost and distance, preserving up to four literal results in the first five. With no literal matches, suggestions compete for the entire list.

Try a query from the center of the region (output: name or matching key, primary category, distance in meters, packed feature ID):

```sh
cargo run --locked --release -p rowan-region --example search -- data/ru-saint-petersburg "михайл зам"
cargo run --locked --release -p rowan-region --example search -- data/ru-saint-petersburg "банкомат сбер"
```

The reader ranks name matches by text quality and category importance, then by great-circle distance from `center` and feature ID. The result limit applies after ranking. Multiple aliases and categories of the same feature yield a single hit. Pass the current map center as `rowan_features::Position` and use the returned `feature_id` with `Region::lookup` for details.

For personalized results, pass `&user.search_profile(now)?` to `Region::search_with_profile(query, center, limit, profile)` on each search (`now` is Unix time in seconds). The user store caches a sorted snapshot and refreshes it after writes or an hour of decay. Disabling personalization returns an empty profile, including for bookmarks. `Region::search` always runs without a profile.

Bookmarks and repeated interactions reduce the ranking distance of nearby matches within a relevance tier, including spelling alternatives. One card view alone has no effect. The [distance adjustment](../../core/region/src/search/ranking.rs) fades with distance and depends on the category. For example, it discounts pharmacies by at most 80 meters and never discounts benches. The displayed distance is always measured from the map center.

## SQLite format

The [schema](src/sqlite/schema.sql) uses `application_id = 0x52574E50` (`RWNP`) and `user_version = 2`. Regenerate version 1 databases from the source PBF: the old catalog lacks non-place features. Open the completed file read-only. The compiler builds a temporary database beside the destination, compacts it and checks integrity and foreign keys before replacing the output.

- `metadata` identifies the region, build UUID, compiler and classification versions. `osm_timestamp` is the PBF replication timestamp in Unix seconds when available. The optional `compression_dictionary` is a binary Zstandard dictionary shared by this build.
- `features` covers the same elements as `--all-features`. Its primary key encodes `4 * osm_id + kind` (node 0, way 1, relation 2). `geometry_type` is 0 for points, 1 for lines and 2 for areas. Only points store source coordinates here. `osm_version` is nullable.
- `tag_sets` stores each distinct set of original tags once, independent of element identity, version and position. `tags` is a UTF-8 JSON object (`codec = 0`) or a Zstandard frame containing that JSON (`codec = 1`). Decode the latter using this database's dictionary. Small extracts skip training; individual records remain raw if compression does not reduce their size.
- `places.id` references `features.id`. Each catalog entry has a display point, a primary category and the original `name` or `NULL`. All coordinates use degrees × 10⁷. Non-catalog categories can be recovered with `rowan_features::classify` on the decoded tags.
- `extra_categories` stores additional categories in rank order, starting at 1.
- `search_names` indexes normalized names, aliases, brands and operators. Use `rowan_features::search_key` to normalize queries. A single key may refer to many places.
- `search_fts` is an optional FTS5 dictionary with one row per distinct `search_names.key`, inserted in key order. The compiler builds and checks it once per region. On older v2 maps the first search builds a temporary index for the open connection. The installed files and their checksums stay unchanged.

Look up a feature by ID without requiring a catalog entry:

```sql
SELECT f.osm_version, f.geometry_type, f.lon_e7, f.lat_e7, t.codec, t.tags
FROM features AS f
JOIN tag_sets AS t ON t.id = f.tag_set_id
WHERE f.id = ?;
```

## Catalog import behavior

SQLite generation starts with one metadata pass. It uses a build-only unique index over canonical tag JSON, then drops the index before compressing the distinct sets. The catalog takes three passes: relations, ways, then nodes. It retains geometry dependencies for matching areas rather than loading every node into memory. Keep the input unchanged during import. The output directory must exist. A failed read leaves an existing export intact.

Only supported categories are imported. Nodes, closed ways and `multipolygon` or `boundary` relations with way rings are supported. An empty ring role is treated as outer. Nested relation rings, incomplete geometry and invalid polygons are reported on stderr and skipped. The source bounding box, if present, applies to the final display point. Display points do not preserve editable polygon geometry. Separate OSM elements are never merged by name or location.

Run `cargo test --locked --workspace` to exercise the importer. The tiny synthetic PBF fixture includes three different element types numbered 10, a split outer ring with a reversed segment, a courtyard, an incomplete relation, an open way and an explicit `area=no`.

The example extract is provided by [BBBike](https://extract.bbbike.org/). Map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), ODbL 1.0.
