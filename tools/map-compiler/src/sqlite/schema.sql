PRAGMA application_id = 0x52574E50; -- RWNP
PRAGMA user_version = 2;

CREATE TABLE metadata (
    key TEXT PRIMARY KEY,
    value ANY NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE tag_sets (
    id INTEGER PRIMARY KEY,
    codec INTEGER NOT NULL CHECK (codec IN (0, 1)),
    tags BLOB NOT NULL
) STRICT;

CREATE TABLE features (
    id INTEGER PRIMARY KEY,
    osm_version INTEGER,
    geometry_type INTEGER NOT NULL CHECK (geometry_type IN (0, 1, 2)),
    lon_e7 INTEGER CHECK (lon_e7 BETWEEN -1800000000 AND 1800000000),
    lat_e7 INTEGER CHECK (lat_e7 BETWEEN -900000000 AND 900000000),
    tag_set_id INTEGER NOT NULL REFERENCES tag_sets(id),
    CHECK ((geometry_type = 0 AND lon_e7 IS NOT NULL AND lat_e7 IS NOT NULL)
        OR (geometry_type <> 0 AND lon_e7 IS NULL AND lat_e7 IS NULL))
) STRICT;

CREATE TABLE places (
    id INTEGER PRIMARY KEY REFERENCES features(id),
    lon_e7 INTEGER NOT NULL CHECK (lon_e7 BETWEEN -1800000000 AND 1800000000),
    lat_e7 INTEGER NOT NULL CHECK (lat_e7 BETWEEN -900000000 AND 900000000),
    category TEXT NOT NULL,
    name TEXT
) STRICT;

CREATE TABLE extra_categories (
    place_id INTEGER NOT NULL REFERENCES places(id),
    rank INTEGER NOT NULL CHECK (rank > 0),
    category TEXT NOT NULL,
    PRIMARY KEY (place_id, rank)
) STRICT, WITHOUT ROWID;

CREATE TABLE search_names (
    key TEXT NOT NULL,
    place_id INTEGER NOT NULL REFERENCES places(id),
    PRIMARY KEY (key, place_id)
) STRICT, WITHOUT ROWID;
