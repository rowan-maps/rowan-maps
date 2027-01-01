ALTER TABLE settings ADD COLUMN history_enabled INTEGER NOT NULL DEFAULT 1;

CREATE TABLE search_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    region TEXT NOT NULL,
    timestamp INTEGER NOT NULL,
    query TEXT,
    normalized TEXT,
    feature_id INTEGER,
    CHECK ((query IS NULL) = (normalized IS NULL)),
    CHECK ((query IS NULL) <> (feature_id IS NULL)),
    UNIQUE (region, normalized),
    UNIQUE (region, feature_id)
) STRICT;

PRAGMA user_version=3;
