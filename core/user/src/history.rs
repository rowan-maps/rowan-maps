use crate::UserData;
use anyhow::{Context, Result};
use rowan_features::{FeatureId, search_key};
use rusqlite::params;

/// A confirmed query or a selected place. Resolve place details against the
/// current map instead of persisting stale names, addresses or coordinates.
pub struct HistoryEntry {
    pub id: i64,
    pub timestamp: i64,
    pub query: Option<String>,
    pub feature_id: Option<FeatureId>,
}

impl UserData {
    pub fn history_enabled(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT history_enabled FROM settings WHERE id=1",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn set_history_enabled(&self, enabled: bool) -> Result<()> {
        self.db.execute(
            "UPDATE settings SET history_enabled=? WHERE id=1",
            [enabled],
        )?;
        Ok(())
    }

    pub fn remember_query(&mut self, region: &str, query: &str, timestamp: i64) -> Result<()> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(());
        }
        self.remember(region, Some(query), None, timestamp)
    }

    pub fn remember_place(&mut self, region: &str, id: FeatureId, timestamp: i64) -> Result<()> {
        self.remember(region, None, Some(id), timestamp)
    }

    fn remember(
        &mut self,
        region: &str,
        query: Option<&str>,
        id: Option<FeatureId>,
        timestamp: i64,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        // A replacement gets a fresh ID, so two choices made in the same
        // second still have a stable order and stale deletes cannot remove it.
        let inserted = tx.execute(
            "INSERT OR REPLACE INTO search_history(region,timestamp,query,normalized,feature_id)
             SELECT ?,?,?,?,? FROM settings WHERE id=1 AND history_enabled",
            params![
                region,
                timestamp,
                query,
                query.map(search_key),
                id.map(FeatureId::raw)
            ],
        )?;
        if inserted != 0 {
            tx.execute(
                "DELETE FROM search_history WHERE id IN
                        (SELECT id FROM search_history ORDER BY id DESC LIMIT -1 OFFSET 100)",
                [],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn history(&self, region: &str) -> Result<Vec<HistoryEntry>> {
        let mut statement = self.db.prepare(
            "SELECT id, timestamp, query, feature_id FROM search_history
             WHERE region=? ORDER BY id DESC",
        )?;
        let mut rows = statement.query([region])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let feature_id = row
                .get::<_, Option<i64>>(3)?
                .map(|raw| FeatureId::from_raw(raw).context("invalid history ID"))
                .transpose()?;
            entries.push(HistoryEntry {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                query: row.get(2)?,
                feature_id,
            });
        }
        Ok(entries)
    }

    pub fn remove_history(&self, id: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM search_history WHERE id=?", [id])?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.db.execute("DELETE FROM search_history", [])?;
        Ok(())
    }
}
