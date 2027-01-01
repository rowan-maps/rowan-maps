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
    assert!((store.familiarity(id(), 1799)? - 4.0).abs() < 0.01);
    store.record(id(), View, 1800)?;
    let second = store.familiarity(id(), 1800)?;
    assert!(second > 4.4 && second < 4.6);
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
    assert!((store.familiarity(id(), 3602)? - 3.0).abs() < 0.01);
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
