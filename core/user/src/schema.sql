CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK(id=1),
    imported INTEGER NOT NULL DEFAULT 0,
    enabled INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT INTO settings(id) VALUES(1);

CREATE TABLE bookmarks (feature_id INTEGER PRIMARY KEY) STRICT;

CREATE TABLE familiarity (
    feature_id INTEGER PRIMARY KEY,
    score REAL NOT NULL,
    window_start INTEGER NOT NULL,
    weight REAL NOT NULL
) STRICT;

PRAGMA user_version=1;
