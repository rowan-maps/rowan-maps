use crate::{Coordinates, Route, RouteError};
use rowan_navigation::{Fix, Leg, Navigation, Status, Step};
use std::sync::{Arc, Mutex};

#[derive(uniffi::Enum)]
pub enum NavigationStatus {
    Uncertain,
    Tracking,
    OffRoute,
    Arrived,
}

#[derive(uniffi::Record)]
pub struct NavigationProgress {
    pub status: NavigationStatus,
    pub leg_index: u32,
    pub segment_index: u32,
    pub segment_fraction: f64,
    pub step_index: u32,
    pub traveled_m: f64,
    pub remaining_m: f64,
    pub remaining_s: f64,
}

/// One in-memory session per selected route, independent of the routing engine.
#[derive(uniffi::Object)]
pub struct NativeNavigation {
    session: Mutex<Navigation>,
}

#[uniffi::export]
impl NativeNavigation {
    #[uniffi::constructor]
    pub fn new(route: Route) -> Result<Arc<Self>, RouteError> {
        let legs = route
            .legs
            .into_iter()
            .map(|leg| Leg {
                shape: leg.shape.into_iter().map(Into::into).collect(),
                steps: leg
                    .steps
                    .into_iter()
                    .map(|step| Step {
                        end_index: step.end_index as usize,
                        duration_s: step.duration_s,
                    })
                    .collect(),
            })
            .collect();
        let session = Navigation::new(legs).ok_or(RouteError::InvalidResponse)?;
        Ok(Arc::new(Self {
            session: Mutex::new(session),
        }))
    }

    /// Use a monotonic timestamp, e.g. Android Location.elapsedRealtimeNanos / 1_000_000.
    pub fn update(
        &self,
        position: Coordinates,
        timestamp_ms: u64,
        accuracy_m: f64,
        speed_mps: Option<f64>,
    ) -> NavigationProgress {
        let mut session = self
            .session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let progress = session.update(Fix {
            position: position.into(),
            timestamp_ms,
            accuracy_m,
            speed_mps,
        });
        NavigationProgress {
            status: match progress.status {
                Status::Uncertain => NavigationStatus::Uncertain,
                Status::Tracking => NavigationStatus::Tracking,
                Status::OffRoute => NavigationStatus::OffRoute,
                Status::Arrived => NavigationStatus::Arrived,
            },
            leg_index: progress.leg_index as u32,
            segment_index: progress.segment_index as u32,
            segment_fraction: progress.segment_fraction,
            step_index: progress.step_index as u32,
            traveled_m: progress.traveled_m,
            remaining_m: progress.remaining_m,
            remaining_s: progress.remaining_s,
        }
    }
}
