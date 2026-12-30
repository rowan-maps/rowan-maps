use serde_json::Value;
use std::{fs, process::Command};

#[test]
fn sqlite_export_preserves_identity_unnamed_places_and_categories() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("places.sqlite");
    let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["--input", "tests/places.osm.pbf", "--output"])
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
    assert_eq!(scalar("PRAGMA user_version"), 1);
    assert_eq!(scalar("PRAGMA application_id"), 0x52574E50);
    assert_eq!(
        scalar("SELECT count(*) FROM places WHERE id IN (40,41,42)"),
        3
    );
    assert_eq!(scalar("SELECT count(*) FROM places WHERE codec=0"), 3);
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
            "SELECT count(*) FROM places WHERE id=40 AND category='bakery' AND name IS NULL AND osm_version=7"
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
    let bytes: Vec<u8> = db
        .query_row("SELECT tags FROM places WHERE id=40", [], |row| row.get(0))
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["custom:tag"],
        "keep me"
    );
}

#[test]
fn import_preserves_osm_identity_tags_and_area_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("places.jsonl");
    let status = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
        .args(["--input", "tests/places.osm.pbf", "--output"])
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
    for extension in ["jsonl", "sqlite"] {
        let output = dir.path().join(format!("places.{extension}"));
        fs::write(&output, "previous").unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_map-compiler"))
            .arg("--input")
            .arg(&source)
            .arg("--output")
            .arg(&output)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert_eq!(fs::read_to_string(output).unwrap(), "previous");
    }
}
