-- A street ID identifies a spelling, not a particular road or settlement.
CREATE TABLE streets (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE localities (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE street_segments (
    street_id INTEGER NOT NULL REFERENCES streets(id),
    feature_id INTEGER NOT NULL REFERENCES features(id),
    lon_e7 INTEGER NOT NULL CHECK (lon_e7 BETWEEN -1800000000 AND 1800000000),
    lat_e7 INTEGER NOT NULL CHECK (lat_e7 BETWEEN -900000000 AND 900000000),
    PRIMARY KEY (street_id, feature_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE addresses (
    street_id INTEGER NOT NULL REFERENCES streets(id),
    number TEXT NOT NULL CHECK (length(number) > 0),
    feature_id INTEGER NOT NULL REFERENCES features(id),
    lon_e7 INTEGER NOT NULL CHECK (lon_e7 BETWEEN -1800000000 AND 1800000000),
    lat_e7 INTEGER NOT NULL CHECK (lat_e7 BETWEEN -900000000 AND 900000000),
    locality_id INTEGER REFERENCES localities(id),
    building INTEGER NOT NULL CHECK (building IN (0,1)),
    PRIMARY KEY (street_id, number, feature_id)
) STRICT, WITHOUT ROWID;

-- NULL building_id means the place supplies its own street or locality.
CREATE TABLE place_addresses (
    street_id INTEGER NOT NULL REFERENCES streets(id),
    place_id INTEGER NOT NULL REFERENCES places(id),
    building_id INTEGER REFERENCES features(id) CHECK (building_id <> place_id),
    PRIMARY KEY (street_id, place_id)
) STRICT, WITHOUT ROWID;
