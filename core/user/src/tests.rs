use super::*;
use Interaction::{Contact, View};

fn id() -> FeatureId {
    FeatureId::from_raw(40_000_000_005).unwrap()
}

#[test]
fn retrying_import_cannot_restore_removed_bookmarks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    let other = FeatureId::from_raw(8).unwrap();
    let mut store = UserData::open(&path)?;
    store.set_bookmark(other, true)?;
    store.import_bookmarks(&[id(), id()])?;
    assert_eq!(store.bookmarks()?, [other, id()]);
    store.set_bookmark(id(), false)?;
    drop(store);
    let mut store = UserData::open(&path)?;
    store.import_bookmarks(&[id()])?;
    assert_eq!(store.bookmarks()?, [other]);
    Ok(())
}

#[test]
fn strongest_action_wins_and_repeated_views_do_not_extend_the_window() -> Result<()> {
    let mut store = UserData::open(":memory:")?;
    store.record(id(), View, 0)?;
    store.record(id(), View, 600)?;
    store.record(id(), Contact, 900)?;
    store.record(id(), Contact, 1799)?;
    assert!((store.familiarity(id(), 1799)? - 2.0).abs() < 0.01);
    store.record(id(), View, 1800)?;
    let second = store.familiarity(id(), 1800)?;
    assert!(second > 2.4 && second < 2.6);
    store.record(id(), View, 86400)?;
    assert!(store.familiarity(id(), 86400)? > second + 0.8);
    Ok(())
}

#[test]
fn contact_upgrades_a_discounted_view_only_once() -> Result<()> {
    let mut store = UserData::open(":memory:")?;
    store.record(id(), View, 0)?;
    store.record(id(), View, 3600)?;
    store.record(id(), Contact, 3601)?;
    store.record(id(), Contact, 3602)?;
    assert!((store.familiarity(id(), 3602)? - 2.0).abs() < 0.01);
    Ok(())
}

#[test]
fn upgrades_old_contacts_once_without_rewriting_previous_windows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    let db = Connection::open(&path)?;
    db.execute_batch(include_str!("schema.sql"))?;
    db.execute_batch(
        "INSERT INTO familiarity VALUES(4,7,100,4),(8,5,100,2),(12,3,100,1);
                      INSERT INTO bookmarks VALUES(4)",
    )?;
    drop(db);
    for _ in 0..2 {
        let mut store = UserData::open(&path)?;
        for (raw, expected) in [(4, 5.0), (8, 4.0), (12, 4.0)] {
            let feature = FeatureId::from_raw(raw).unwrap();
            store.record(feature, Contact, 100)?;
            assert_eq!(store.familiarity(feature, 100)?, expected);
        }
        assert_eq!(store.bookmarks()?, [FeatureId::from_raw(4).unwrap()]);
    }
    Ok(())
}

#[test]
fn decay_is_continuous_across_reopens_and_clock_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    UserData::open(&path)?.record(id(), View, 5000)?;
    let mut store = UserData::open(&path)?;
    assert_eq!(store.familiarity(id(), 0)?, 1.0);
    assert_eq!(store.familiarity(id(), 5000 + 30 * 86400)?, 0.5);
    store.record(id(), View, 5000 + 30 * 86400)?;
    assert_eq!(store.familiarity(id(), 5000 + 60 * 86400)?, 0.75);
    Ok(())
}

#[test]
fn disabling_stops_reads_and_writes_and_clearing_keeps_bookmarks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    let mut store = UserData::open(&path)?;
    store.set_bookmark(id(), true)?;
    store.record(id(), View, 0)?;
    store.set_enabled(false)?;
    drop(store);
    let mut store = UserData::open(path)?;
    assert!(!store.enabled()?);
    assert_eq!(store.familiarity(id(), 0)?, 0.0);
    store.record(id(), Contact, 10)?;
    store.set_enabled(true)?;
    assert_eq!(store.familiarity(id(), 10)?.round(), 1.0);
    store.clear_statistics()?;
    assert_eq!(store.familiarity(id(), 10)?, 0.0);
    assert_eq!(store.bookmarks()?, [id()]);
    Ok(())
}

#[test]
fn profile_tracks_preferences_decay_and_changes_from_another_handle() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    let mut store = UserData::open(&path)?;
    let other = UserData::open(&path)?;
    let saved = FeatureId::from_raw(8).unwrap();
    assert_eq!(store.search_profile(0)?.signal(id()), 0.0);
    store.record(id(), View, 0)?;
    assert_eq!(store.search_profile(0)?.signal(id()), 0.0);
    store.record(id(), Contact, 1)?;
    let first = store.search_profile(1)?;
    assert!((first.signal(id()) - 0.2).abs() < 0.001);
    other.set_bookmark(saved, true)?;
    let profile = store.search_profile(1)?;
    assert!(profile.signal(saved) > profile.signal(id()));
    assert_eq!(first.signal(saved), 0.0);
    assert_eq!(store.search_profile(31 * DAY)?.signal(id()), 0.0);
    store.set_bookmark(id(), true)?;
    assert!(store.search_profile(1)?.signal(id()) > profile.signal(saved));
    store.clear_statistics()?;
    assert_eq!(store.search_profile(1)?.signal(id()), profile.signal(saved));
    store.set_enabled(false)?;
    assert_eq!(store.search_profile(1)?.signal(saved), 0.0);
    store.set_enabled(true)?;
    store.set_bookmark(id(), false)?;
    assert_eq!(store.search_profile(1)?.signal(id()), 0.0);
    assert!(store.search_profile(1)?.signal(saved) > 0.0);
    Ok(())
}

#[test]
fn history_remembers_only_the_latest_choice_in_each_region() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    let mut store = UserData::open(&path)?;
    store.remember_query("spb", "  ПЯТЁРОЧКА ", 10)?;
    store.remember_place("spb", id(), 11)?;
    store.remember_query("spb", "пятерочка", 12)?;
    store.remember_query("other", "пятерочка", 13)?;
    store.remember_place("spb", id(), 14)?;
    drop(store);
    let store = UserData::open(path)?;
    let entries = store.history("spb")?;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].feature_id, Some(id()));
    assert_eq!(entries[0].timestamp, 14);
    assert_eq!(entries[1].query.as_deref(), Some("пятерочка"));
    store.remove_history(entries[1].id)?;
    assert_eq!(store.history("spb")?.len(), 1);
    assert_eq!(store.history("other")?.len(), 1);
    Ok(())
}

#[test]
fn history_has_a_separate_switch_and_clear_action() -> Result<()> {
    let mut store = UserData::open(":memory:")?;
    store.set_bookmark(id(), true)?;
    store.record(id(), Contact, 0)?;
    store.remember_query("spb", "кафе", 1)?;
    store.set_history_enabled(false)?;
    store.remember_place("spb", id(), 2)?;
    store.remember_query("spb", "аптека", 3)?;
    assert_eq!(store.history("spb")?.len(), 1);
    store.clear_history()?;
    assert!(store.history("spb")?.is_empty());
    assert_eq!(store.bookmarks()?, [id()]);
    assert_eq!(store.familiarity(id(), 0)?, 2.0);
    store.set_history_enabled(true)?;
    store.set_enabled(false)?;
    store.remember_place("spb", id(), 4)?;
    store.clear_statistics()?;
    assert_eq!(store.history("spb")?.len(), 1);
    Ok(())
}

#[test]
fn history_is_bounded_even_with_identical_timestamps() -> Result<()> {
    let mut store = UserData::open(":memory:")?;
    for i in 0..110 {
        store.remember_query("spb", &format!("кафе {i}"), 123)?;
    }
    store.remember_query("spb", "  ", 124)?;
    let entries = store.history("spb")?;
    assert_eq!(entries.len(), 100);
    assert_eq!(entries[0].query.as_deref(), Some("кафе 109"));
    assert_eq!(entries.last().unwrap().query.as_deref(), Some("кафе 10"));
    Ok(())
}

#[test]
fn unknown_versions_are_not_overwritten() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("user.sqlite");
    Connection::open(&path)?.execute_batch("PRAGMA user_version=9")?;
    assert!(UserData::open(&path).is_err());
    assert_eq!(
        Connection::open(path)?.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?,
        9
    );
    Ok(())
}
