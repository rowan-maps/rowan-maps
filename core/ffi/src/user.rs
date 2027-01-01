use rowan_features::FeatureId;
use rowan_user::{Interaction, UserData};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum UserDataError {
    #[error("Invalid feature ID")]
    InvalidId,
    #[error("Cannot access user data: {reason}")]
    Storage { reason: String },
}

impl From<anyhow::Error> for UserDataError {
    fn from(error: anyhow::Error) -> Self {
        Self::Storage {
            reason: error.to_string(),
        }
    }
}

fn feature_id(raw: i64) -> Result<FeatureId, UserDataError> {
    FeatureId::from_raw(raw).ok_or(UserDataError::InvalidId)
}

#[derive(uniffi::Object)]
pub struct NativeUserData(Mutex<UserData>);

impl NativeUserData {
    pub(crate) fn search_profile(&self) -> Result<rowan_user::SearchProfile, UserDataError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        Ok(self.store()?.search_profile(now)?)
    }

    fn store(&self) -> Result<MutexGuard<'_, UserData>, UserDataError> {
        self.0.lock().map_err(|_| UserDataError::Storage {
            reason: "store unavailable".into(),
        })
    }
}

#[derive(uniffi::Enum)]
pub enum UserAction {
    View,
    Contact,
}

#[derive(uniffi::Record)]
pub struct SearchHistoryEntry {
    pub id: i64,
    pub timestamp: i64,
    pub query: Option<String>,
    pub feature_id: Option<i64>,
}

#[uniffi::export]
impl NativeUserData {
    #[uniffi::constructor]
    pub fn open(path: String, legacy_bookmarks: Vec<i64>) -> Result<Arc<Self>, UserDataError> {
        let mut store = UserData::open(path)?;
        let ids = legacy_bookmarks
            .into_iter()
            .map(feature_id)
            .collect::<Result<Vec<_>, _>>()?;
        store.import_bookmarks(&ids)?;
        Ok(Arc::new(Self(Mutex::new(store))))
    }

    pub fn bookmarks(&self) -> Result<Vec<i64>, UserDataError> {
        Ok(self
            .store()?
            .bookmarks()?
            .into_iter()
            .map(FeatureId::raw)
            .collect())
    }

    pub fn set_bookmark(&self, id: i64, saved: bool) -> Result<(), UserDataError> {
        Ok(self.store()?.set_bookmark(feature_id(id)?, saved)?)
    }

    pub fn personalization_enabled(&self) -> Result<bool, UserDataError> {
        Ok(self.store()?.enabled()?)
    }

    pub fn set_personalization_enabled(&self, enabled: bool) -> Result<(), UserDataError> {
        Ok(self.store()?.set_enabled(enabled)?)
    }

    pub fn clear_statistics(&self) -> Result<(), UserDataError> {
        Ok(self.store()?.clear_statistics()?)
    }

    pub fn record(&self, id: i64, action: UserAction, now: i64) -> Result<(), UserDataError> {
        let event = match action {
            UserAction::View => Interaction::View,
            UserAction::Contact => Interaction::Contact,
        };
        Ok(self.store()?.record(feature_id(id)?, event, now)?)
    }

    pub fn familiarity(&self, id: i64, now: i64) -> Result<f64, UserDataError> {
        Ok(self.store()?.familiarity(feature_id(id)?, now)?)
    }

    pub fn history_enabled(&self) -> Result<bool, UserDataError> {
        Ok(self.store()?.history_enabled()?)
    }

    pub fn set_history_enabled(&self, enabled: bool) -> Result<(), UserDataError> {
        Ok(self.store()?.set_history_enabled(enabled)?)
    }

    pub fn remember_query(
        &self,
        region: String,
        query: String,
        now: i64,
    ) -> Result<(), UserDataError> {
        Ok(self.store()?.remember_query(&region, &query, now)?)
    }

    pub fn remember_place(&self, region: String, id: i64, now: i64) -> Result<(), UserDataError> {
        Ok(self
            .store()?
            .remember_place(&region, feature_id(id)?, now)?)
    }

    pub fn history(&self, region: String) -> Result<Vec<SearchHistoryEntry>, UserDataError> {
        Ok(self
            .store()?
            .history(&region)?
            .into_iter()
            .map(|entry| SearchHistoryEntry {
                id: entry.id,
                timestamp: entry.timestamp,
                query: entry.query,
                feature_id: entry.feature_id.map(FeatureId::raw),
            })
            .collect())
    }

    pub fn remove_history(&self, id: i64) -> Result<(), UserDataError> {
        Ok(self.store()?.remove_history(id)?)
    }

    pub fn clear_history(&self) -> Result<(), UserDataError> {
        Ok(self.store()?.clear_history()?)
    }
}
