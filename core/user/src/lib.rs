//! Device-local data keyed by stable OSM feature IDs, independent of region builds.
use anyhow::{Context, Result, bail};
use rowan_features::FeatureId;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

#[cfg(test)]
mod tests;

const WINDOW: i64 = 30 * 60;
const DAY: i64 = 86400;
const VIEW_WEIGHT: f64 = 1.0;
const CONTACT_WEIGHT: f64 = 4.0;

pub enum Interaction {
    View,
    Contact,
}

pub struct UserData {
    db: Connection,
}

fn decay(score: f64, elapsed: i64) -> f64 {
    score * (-(elapsed.max(0) as f64) / (30 * DAY) as f64).exp2()
}

fn enabled(db: &Connection) -> Result<bool> {
    Ok(
        db.query_row("SELECT enabled FROM settings WHERE id=1", [], |row| {
            row.get(0)
        })?,
    )
}

impl UserData {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut db = Connection::open(path)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? {
            0 => tx.execute_batch(include_str!("schema.sql"))?,
            1 => (),
            version => bail!("unsupported user database version {version}"),
        }
        tx.commit()?;
        Ok(Self { db })
    }

    /// Commit the marker with the import. The caller can safely retry if
    /// interrupted before removing the old preferences.
    pub fn import_bookmarks(&mut self, ids: &[FeatureId]) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE settings SET imported=1 WHERE id=1 AND imported=0",
            [],
        )? == 1
        {
            let mut insert = tx.prepare("INSERT OR IGNORE INTO bookmarks VALUES (?)")?;
            for id in ids {
                insert.execute([id.raw()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn bookmarks(&self) -> Result<Vec<FeatureId>> {
        let mut statement = self
            .db
            .prepare("SELECT feature_id FROM bookmarks ORDER BY feature_id")?;
        statement
            .query_map([], |row| row.get(0))?
            .map(|raw| FeatureId::from_raw(raw?).context("invalid bookmark ID"))
            .collect()
    }

    pub fn set_bookmark(&self, id: FeatureId, saved: bool) -> Result<()> {
        let sql = if saved {
            "INSERT OR IGNORE INTO bookmarks VALUES (?)"
        } else {
            "DELETE FROM bookmarks WHERE feature_id=?"
        };
        self.db.execute(sql, [id.raw()])?;
        Ok(())
    }

    pub fn enabled(&self) -> Result<bool> {
        enabled(&self.db)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<()> {
        self.db
            .execute("UPDATE settings SET enabled=? WHERE id=1", [enabled])?;
        Ok(())
    }

    pub fn clear_statistics(&self) -> Result<()> {
        self.db.execute("DELETE FROM familiarity", [])?;
        Ok(())
    }

    /// `now` is Unix time in seconds. Store one aggregate per feature, not
    /// a sequence of visits. A stronger action upgrades the current window.
    pub fn record(&mut self, id: FeatureId, action: Interaction, now: i64) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !enabled(&tx)? {
            return Ok(());
        }
        let previous = tx
            .query_row(
                "SELECT score, window_start, weight FROM familiarity WHERE feature_id=?",
                [id.raw()],
                |row| {
                    Ok((
                        row.get::<_, f64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, f64>(2)?,
                    ))
                },
            )
            .optional()?;
        let mut weight = match action {
            Interaction::View => VIEW_WEIGHT,
            Interaction::Contact => CONTACT_WEIGHT,
        };
        let mut score = 0.0;
        if let Some((old, start, last_weight)) = previous {
            let elapsed = now.saturating_sub(start);
            if elapsed < WINDOW {
                // A contact is stronger than a view even at half weight.
                // Keep the original window's day discount and timestamp.
                if matches!(action, Interaction::Contact) && last_weight <= VIEW_WEIGHT {
                    let upgraded = last_weight * CONTACT_WEIGHT / VIEW_WEIGHT;
                    tx.execute(
                        "UPDATE familiarity SET score=score-weight+?1, weight=?1 WHERE feature_id=?2",
                        params![upgraded, id.raw()],
                    )?;
                    tx.commit()?;
                }
                return Ok(());
            }
            score = decay(old, elapsed);
            // Separate days are stronger evidence than repeated checks on one day.
            if start.div_euclid(DAY) == now.div_euclid(DAY) {
                weight *= 0.5;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO familiarity(feature_id,score,window_start,weight) VALUES (?,?,?,?)",
            params![id.raw(),score+weight,now,weight],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn familiarity(&self, id: FeatureId, now: i64) -> Result<f64> {
        Ok(self
            .db
            .query_row(
                "SELECT score, window_start FROM familiarity
             WHERE feature_id=? AND (SELECT enabled FROM settings WHERE id=1)",
                [id.raw()],
                |row| Ok(decay(row.get(0)?, now.saturating_sub(row.get(1)?))),
            )
            .optional()?
            .unwrap_or_default())
    }
}
