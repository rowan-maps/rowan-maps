use super::{UserData, decay, enabled};
use anyhow::{Context, Result};
use rowan_features::FeatureId;
use std::sync::Arc;

/// Immutable view of local preferences for one search. Cheap to clone;
/// the reader does not need to hold a database lock while ranking places.
#[derive(Clone, Default)]
pub struct SearchProfile(Arc<[(FeatureId, f64)]>);

impl SearchProfile {
    /// Bounded familiarity in [0, 1). A single view has no effect.
    pub fn signal(&self, id: FeatureId) -> f64 {
        self.0
            .binary_search_by_key(&id.raw(), |(feature, _)| feature.raw())
            .map_or(0.0, |index| self.0[index].1)
    }
}

pub(super) struct CachedProfile {
    loaded_at: i64,
    changes: u64,
    data_version: i64,
    profile: SearchProfile,
}

impl UserData {
    /// Refresh on local or external writes, a clock rollback, or an hour of decay.
    /// `now` is Unix time in seconds.
    pub fn search_profile(&mut self, now: i64) -> Result<SearchProfile> {
        let changes = self.db.total_changes();
        let data_version = self
            .db
            .query_row("PRAGMA data_version", [], |row| row.get(0))?;
        if let Some(cache) = &self.profile
            && changes == cache.changes
            && data_version == cache.data_version
            && (0..3600).contains(&now.saturating_sub(cache.loaded_at))
        {
            return Ok(cache.profile.clone());
        }
        let tx = self.db.transaction()?;
        let mut entries = Vec::new();
        if enabled(&tx)? {
            let mut statement = tx.prepare(
                "SELECT feature_id, coalesce(score,0.0), coalesce(window_start,0),
                        bookmarks.feature_id IS NOT NULL
                 FROM familiarity FULL OUTER JOIN bookmarks USING(feature_id)
                 ORDER BY feature_id",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let id = FeatureId::from_raw(row.get(0)?).context("invalid user feature ID")?;
                let age = now.saturating_sub(row.get(2)?);
                let bookmark = if row.get::<_, bool>(3)? { 3.0 } else { 0.0 };
                let score = decay(row.get(1)?, age) + bookmark;
                if score > 1.0 {
                    let excess = score - 1.0;
                    entries.push((id, excess / (excess + 4.0)));
                }
            }
        }
        tx.commit()?;
        let profile = SearchProfile(entries.into());
        self.profile = Some(CachedProfile {
            loaded_at: now,
            changes,
            data_version,
            profile: profile.clone(),
        });
        Ok(profile)
    }
}
