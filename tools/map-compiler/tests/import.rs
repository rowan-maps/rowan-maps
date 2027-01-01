use serde_json::Value;
use std::{fs, process::Command};

fn raw_tags(db: &rusqlite::Connection, id: i64) -> Value {
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT tags FROM features f JOIN tag_sets t ON t.id=f.tag_set_id
             WHERE f.id=? AND t.codec=0",
            [id],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn sqlite_keeps_features_even_with_an_empty_place_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("features.sqlite");
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["features", "--input", "tests/unknown.osm.pbf", "--output"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let db = rusqlite::Connection::open(path).unwrap();
    assert!(
        !db.prepare("SELECT 1 FROM places")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert_eq!(raw_tags(&db, 4)["custom:tag"], "unknown");
    assert_eq!(raw_tags(&db, 17)["landuse"], "grass");
}

#[test]
fn feature_export_retains_unknown_tags_without_inventing_a_category() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("features.jsonl");
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["export", "--input", "tests/unknown.osm.pbf", "--output"])
        .arg(&path)
        .arg("--all-features")
        .output()
        .unwrap();
    assert!(result.status.success());
    let data = fs::read_to_string(path).unwrap();
    let rows: Vec<Value> = data
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["tags"]["custom:tag"], "unknown");
    assert_eq!(rows[0]["categories"], serde_json::json!([]));
    assert_eq!(rows[1]["geometry_type"], "area");
    assert_eq!(rows[1]["tags"]["landuse"], "grass");
}

#[test]
fn infrastructure_is_inspectable_without_polluting_the_place_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let run = |command: &str, filename: &str, extra: &[&str]| {
        let output = dir.path().join(filename);
        let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
            .args([
                command,
                "--input",
                "tests/infrastructure.osm.pbf",
                "--output",
            ])
            .arg(&output)
            .args(extra)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        output
    };
    let catalog = rusqlite::Connection::open(run("features", "places.sqlite", &[])).unwrap();
    let mut statement = catalog
        .prepare("SELECT id,category FROM places ORDER BY id")
        .unwrap();
    let places: Vec<(i64, String)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        places,
        [
            (24, "bicycle_parking".into()),
            (28, "drinking_water".into()),
            (29, "cafe".into()),
            (36, "bench".into())
        ]
    );
    let count = |sql| {
        catalog
            .query_row(sql, [], |r| r.get::<_, usize>(0))
            .unwrap()
    };
    assert_eq!(
        count("SELECT count(*) FROM search_names WHERE key IN ('oak','ring','lake')"),
        0
    );
    assert_eq!(
        count("SELECT count(*) FROM extra_categories WHERE category='building'"),
        0
    );
    assert_eq!(
        count("SELECT value FROM metadata WHERE key='classification_version'"),
        2
    );
    assert_eq!(count("SELECT count(*) FROM features"), 11);
    assert_eq!(
        count(
            "SELECT feature_id FROM street_fts('rin*') JOIN street_segments ON street_id=street_fts.rowid"
        ),
        25
    );
    assert_eq!(count("SELECT count(*) FROM addresses"), 0);
    assert_eq!(
        count(
            "SELECT count(*) FROM features WHERE id=21 AND geometry_type=1 AND lon_e7 IS NULL AND lat_e7 IS NULL"
        ),
        1
    );
    assert_eq!(
        count("SELECT count(*) FROM features WHERE id=22 AND geometry_type=2 AND osm_version=4"),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM features WHERE id=20 AND geometry_type=0 AND lon_e7=300300000 AND lat_e7=590400000"
        ),
        1
    );
    assert_eq!(raw_tags(&catalog, 21)["barrier"], "fence");
    assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);

    let export = fs::read_to_string(run("export", "features.jsonl", &["--all-features"])).unwrap();
    let rows: Vec<Value> = export
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 11);
    let find = |kind: &str, id: u64| {
        rows.iter()
            .find(|r| r["osm_type"] == kind && r["osm_id"] == id)
            .unwrap()
    };
    assert_eq!(find("node", 5)["tags"]["species"], "Quercus robur");
    assert_eq!(find("node", 6)["tags"]["access"], "private");
    assert_eq!(
        find("node", 8)["categories"],
        serde_json::json!(["street_lamp", "power_pole"])
    );
    assert_eq!(find("way", 5)["geometry_type"], "line");
    assert_eq!(find("way", 6)["geometry_type"], "line");
    assert_eq!(
        find("way", 7)["categories"],
        serde_json::json!(["cafe", "building"])
    );
    assert_eq!(find("way", 8)["geometry_type"], "area");
    assert_eq!(find("way", 9)["geometry_type"], "area");
    assert_eq!(
        find("relation", 5)["categories"],
        serde_json::json!(["water_body"])
    );
    assert_eq!(find("relation", 5)["osm_version"], 4);
}

#[test]
fn sqlite_export_preserves_identity_unnamed_places_and_categories() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("places.sqlite");
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["features", "--input", "tests/places.osm.pbf", "--output"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let db =
        rusqlite::Connection::open_with_flags(&output, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let scalar = |sql| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(scalar("PRAGMA user_version"), 2);
    assert_eq!(
        scalar("SELECT count(*) FROM search_fts"),
        scalar("SELECT count(DISTINCT key) FROM search_names")
    );
    assert_eq!(
        scalar("SELECT count(*) FROM search_fts WHERE search_fts MATCH 'каф*'"),
        1
    );
    assert_eq!(scalar("PRAGMA application_id"), 0x52574E50);
    assert_eq!(
        scalar("SELECT count(*) FROM places WHERE id IN (40,41,42)"),
        3
    );
    assert_eq!(scalar("SELECT count(*) FROM tag_sets WHERE codec<>0"), 0);
    // An unresolved relation still has inspectable metadata, but no place.
    assert_eq!(
        scalar("SELECT count(*) FROM features WHERE id IN (42,46)"),
        2
    );
    assert_eq!(
        scalar("SELECT count(DISTINCT tag_set_id) FROM features WHERE id IN (42,46)"),
        1
    );
    assert_eq!(
        scalar("SELECT count(DISTINCT osm_version) FROM features WHERE id IN (42,46)"),
        2
    );
    assert_eq!(scalar("SELECT count(*) FROM places WHERE id=46"), 0);
    assert_eq!(
        scalar("SELECT count(*) FROM sqlite_schema WHERE name='raw_tags'"),
        0
    );
    assert_eq!(
        scalar("SELECT count(*) FROM metadata WHERE key='compression_dictionary'"),
        0
    );
    assert_eq!(
        scalar("SELECT count(*) FROM metadata WHERE key='region_id' AND value='places'"),
        1
    );
    assert_eq!(
        scalar(
            "SELECT count(*) FROM places JOIN features USING(id) WHERE id=40 AND category='bakery' AND name IS NULL AND osm_version=7"
        ),
        1
    );
    assert_eq!(
        scalar("SELECT place_id FROM extra_categories WHERE category='cafe' AND rank=1"),
        40
    );
    assert_eq!(
        scalar("SELECT place_id FROM search_names WHERE key='кафе'"),
        40
    );
    assert_eq!(raw_tags(&db, 40)["custom:tag"], "keep me");
}

#[test]
fn import_preserves_osm_identity_tags_and_area_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("places.jsonl");
    let status = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["export", "--input", "tests/places.osm.pbf", "--output"])
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    let data = fs::read_to_string(output).unwrap();
    let rows: Vec<Value> = data
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    let find = |kind: &str| {
        rows.iter()
            .find(|r| r["osm_type"] == kind && r["osm_id"] == 10)
            .unwrap()
    };
    let cafe = find("node");
    assert_eq!(cafe["osm_version"], 7);
    assert_eq!(cafe["lat_e7"], 599123456);
    assert_eq!(cafe["tags"]["name:ru"], "Кафе");
    assert_eq!(cafe["tags"]["custom:tag"], "keep me");
    assert_eq!(cafe["categories"], serde_json::json!(["bakery", "cafe"]));
    assert_eq!(find("way")["categories"][0], "pharmacy");
    let area = find("relation");
    assert_eq!(area["categories"][0], "museum");
    let x = area["lon_e7"].as_i64().unwrap();
    let y = area["lat_e7"].as_i64().unwrap();
    assert!((300000000..301000000).contains(&x) && (590000000..591000000).contains(&y));
    assert!(!(300200000..=300800000).contains(&x) || !(590200000..=590800000).contains(&y));
}

#[test]
fn failed_read_does_not_replace_an_existing_export() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("broken.pbf");
    fs::write(&source, b"not a PBF").unwrap();
    for command in ["features", "export"] {
        let output = dir.path().join("previous");
        fs::write(&output, "previous").unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
            .args([command, "--input"])
            .arg(&source)
            .arg("--output")
            .arg(&output)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert_eq!(fs::read_to_string(output).unwrap(), "previous");
    }
}

#[test]
fn subcommand_selects_the_writer_without_a_filename_extension() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output");
    for command in ["features", "export"] {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_map-compiler"));
        cli.args([command, "--input", "tests/places.osm.pbf", "--output"])
            .arg(&path);
        if command == "features" {
            cli.args(["--region-id", "test-region"]);
        }
        let result = cli.output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        if command == "features" {
            let db = rusqlite::Connection::open(&path).unwrap();
            let region: String = db
                .query_row(
                    "SELECT value FROM metadata WHERE key='region_id'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(region, "test-region");
        } else {
            let data = fs::read_to_string(&path).unwrap();
            assert_eq!(data.lines().count(), 3);
            assert!(
                data.lines()
                    .all(|line| serde_json::from_str::<Value>(line).is_ok())
            );
        }
    }
}

#[test]
fn invalid_commands_leave_existing_files_intact() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("previous.sqlite");
    fs::write(&output, "previous").unwrap();
    for args in [
        &[][..],
        &["features", "--all-features"],
        &["export", "--region-id", "test"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
            .args(args)
            .args(["--input", "tests/places.osm.pbf", "--output"])
            .arg(&output)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(fs::read_to_string(&output).unwrap(), "previous");
    }
}
