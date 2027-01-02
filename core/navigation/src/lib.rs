//! Offline progress along an ordered route. No location history or platform I/O.

mod track;
use rowan_features::Position;
pub use track::segment_length_m;
use track::{Candidate, START_WINDOW_M, Track};

#[cfg(test)]
mod tests;

/// One leg per pair of consecutive required stops.
pub struct Leg {
    pub shape: Vec<Position>,
    pub steps: Vec<Step>,
}

/// Consecutive steps share their boundary vertex. Arrival has no segment.
pub struct Step {
    pub end_index: usize,
    pub duration_s: f64,
}

#[derive(Clone, Copy)]
pub struct Fix {
    pub position: Position,
    /// Monotonic time since an arbitrary origin, not wall-clock time.
    pub timestamp_ms: u64,
    pub accuracy_m: f64,
    pub speed_mps: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Uncertain,
    Tracking,
    OffRoute,
    Arrived,
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub status: Status,
    /// Indices are zero-based. Segment and step refer to the current leg.
    pub leg_index: usize,
    pub segment_index: usize,
    /// Matched fraction from segment_index to the next shape vertex, in [0, 1].
    pub segment_fraction: f64,
    pub step_index: usize,
    pub traveled_m: f64,
    pub remaining_m: f64,
    pub remaining_s: f64,
}

const STOP_RADIUS_M: f64 = 15.;
const MAX_ACCURACY_M: f64 = 25.;
const CONFIRM_DEVIATION: u8 = 3;

pub struct Navigation {
    track: Track,
    progress: Progress,
    last_seen: Option<u64>,
    last_match: Option<Fix>,
    initial_candidate: Option<(f64, u64)>,
    misses: u8,
    near_destination: bool,
}

impl Navigation {
    /// Prepare geometry and step timing once. No allocations on subsequent fixes.
    pub fn new(legs: Vec<Leg>) -> Option<Self> {
        let track = Track::new(legs)?;
        let progress = Progress {
            status: Status::Uncertain,
            leg_index: 0,
            segment_index: track.legs[0].segments[0].index,
            segment_fraction: 0.,
            step_index: track.legs[0].segments[0].step,
            traveled_m: 0.,
            remaining_m: track.distance,
            remaining_s: track.duration,
        };
        Some(Self {
            track,
            progress,
            last_seen: None,
            last_match: None,
            initial_candidate: None,
            misses: 0,
            near_destination: false,
        })
    }

    pub fn update(&mut self, fix: Fix) -> Progress {
        if self.progress.status == Status::Arrived
            || self.last_seen.is_some_and(|t| fix.timestamp_ms <= t)
        {
            return self.progress;
        }
        self.last_seen = Some(fix.timestamp_ms);
        if !fix.position.is_valid() || !(0.0..=MAX_ACCURACY_M).contains(&fix.accuracy_m) {
            self.initial_candidate = None;
            self.misses = 0;
            self.near_destination = false;
            self.progress.status = Status::Uncertain;
            return self.progress;
        }
        let leg = &self.track.legs[self.progress.leg_index];
        let Some(candidate) = leg.locate(fix, self.last_match, self.progress.traveled_m) else {
            self.misses = self.misses.saturating_add(1);
            self.near_destination = false;
            self.initial_candidate = None;
            self.progress.status = if self.misses >= CONFIRM_DEVIATION {
                Status::OffRoute
            } else {
                Status::Uncertain
            };
            return self.progress;
        };
        self.misses = 0;
        // Starting away from the origin needs a second consistent observation.
        // Never search beyond the next mandatory stop, even after a GPS gap.
        if self.last_match.is_none() && candidate.along > START_WINDOW_M {
            let previous = self
                .initial_candidate
                .replace((candidate.along, fix.timestamp_ms));
            if !previous.is_some_and(|(along, time)| {
                (candidate.along - along).abs()
                    <= 30. + 55. * ((fix.timestamp_ms - time) as f64 / 1000.)
            }) {
                self.progress.status = Status::Uncertain;
                return self.progress;
            }
        }
        self.initial_candidate = None;
        self.last_match = Some(fix);
        self.advance(candidate, fix.position);
        self.progress
    }

    fn advance(&mut self, candidate: Candidate, position: Position) {
        let p = &mut self.progress;
        let leg = &self.track.legs[p.leg_index];
        p.status = Status::Tracking;
        if candidate.along >= p.traveled_m {
            p.traveled_m = candidate.along;
            p.remaining_m = (self.track.distance - candidate.along).max(0.);
            p.remaining_s = (self.track.duration - candidate.elapsed).max(0.);
            p.segment_index = candidate.index;
            p.segment_fraction = candidate.fraction;
            p.step_index = candidate.step;
        }
        if leg.end_m - candidate.along > leg.stop_radius_m
            || position.distance_m(leg.destination) > leg.stop_radius_m
        {
            self.near_destination = false;
            return;
        }
        if let Some(next) = self.track.legs.get(p.leg_index + 1) {
            p.leg_index += 1;
            p.segment_index = next.segments[0].index;
            p.segment_fraction = 0.;
            p.step_index = next.segments[0].step;
            p.traveled_m = leg.end_m;
            p.remaining_m = self.track.distance - leg.end_m;
            p.remaining_s = self.track.duration - leg.end_s;
        } else if self.near_destination {
            let last = &leg.segments[leg.segments.len() - 1];
            p.segment_index = last.index;
            p.segment_fraction = 1.;
            p.step_index = last.step;
            p.status = Status::Arrived;
            p.traveled_m = self.track.distance;
            p.remaining_m = 0.;
            p.remaining_s = 0.;
        } else {
            self.near_destination = true;
        }
    }
}
