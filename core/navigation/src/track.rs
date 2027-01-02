use super::{Fix, Leg, Position, STOP_RADIUS_M};

const RECENT_SECONDS: f64 = 6.;
pub(super) const START_WINDOW_M: f64 = 40.;
const BACKTRACK_M: f64 = 30.;
const UNKNOWN_SPEED_MPS: f64 = 22.;

pub(super) struct Track {
    pub legs: Vec<PreparedLeg>,
    pub distance: f64,
    pub duration: f64,
}

pub(super) struct PreparedLeg {
    pub segments: Vec<Segment>,
    pub destination: Position,
    pub stop_radius_m: f64,
    pub end_m: f64,
    pub end_s: f64,
}

pub(super) struct Segment {
    pub index: usize,
    pub step: usize,
    origin: Position,
    longitude_scale: f64,
    vector: Vector,
    length: f64,
    start_m: f64,
    start_s: f64,
    duration: f64,
}

pub(super) struct Candidate {
    pub index: usize,
    pub fraction: f64,
    pub step: usize,
    pub along: f64,
    pub elapsed: f64,
}

#[derive(Clone, Copy)]
struct Vector(f64, f64);

impl Vector {
    // Local east/north metres. Subtract in f64 and take the short arc at ±180°.
    fn between(a: Position, b: Position, scale: f64) -> Self {
        let lon = (f64::from(b.lon_e7) - f64::from(a.lon_e7)) / 1e7;
        let lat = (f64::from(b.lat_e7) - f64::from(a.lat_e7)) / 1e7;
        Self((lon - 360. * (lon / 360.).round()) * scale, lat * 111_195.)
    }

    fn dot(self, other: Self) -> f64 {
        self.0 * other.0 + self.1 * other.1
    }
}

fn segment_geometry(origin: Position, target: Position) -> (f64, Vector, f64) {
    let latitude = (f64::from(origin.lat_e7) + f64::from(target.lat_e7)) / 2e7;
    let scale = 111_195. * latitude.to_radians().cos();
    let vector = Vector::between(origin, target, scale);
    (scale, vector, vector.dot(vector).sqrt())
}

/// Use the same distance scale for maneuver offsets and matched progress.
pub fn segment_length_m(origin: Position, target: Position) -> f64 {
    segment_geometry(origin, target).2
}

impl Track {
    pub fn new(legs: Vec<Leg>) -> Option<Self> {
        if legs.is_empty() {
            return None;
        }
        let mut track = Self {
            legs: Vec::with_capacity(legs.len()),
            distance: 0.,
            duration: 0.,
        };
        for leg in legs {
            if leg.shape.len() < 2 || leg.shape.iter().any(|p| !p.is_valid()) {
                return None;
            }
            let mut segments = Vec::with_capacity(leg.shape.len() - 1);
            let leg_start = track.distance;
            let mut begin = 0;
            for (step, timing) in leg.steps.iter().enumerate() {
                let end = timing.end_index;
                if end <= begin
                    || end >= leg.shape.len()
                    || !timing.duration_s.is_finite()
                    || timing.duration_s < 0.
                {
                    return None;
                }
                let first = segments.len();
                let base = track.distance;
                for index in begin..end {
                    let origin = leg.shape[index];
                    let target = leg.shape[index + 1];
                    let (longitude_scale, vector, length) = segment_geometry(origin, target);
                    if length < 0.001 {
                        continue;
                    }
                    segments.push(Segment {
                        index,
                        step,
                        origin,
                        longitude_scale,
                        vector,
                        length,
                        start_m: track.distance,
                        start_s: 0.,
                        duration: 0.,
                    });
                    track.distance += length;
                }
                if segments.len() == first {
                    return None;
                }
                // Distribute time within a maneuver, never across different speeds.
                for segment in &mut segments[first..] {
                    let length = track.distance - base;
                    segment.start_s =
                        track.duration + timing.duration_s * ((segment.start_m - base) / length);
                    segment.duration = timing.duration_s * (segment.length / length);
                }
                track.duration += timing.duration_s;
                begin = end;
            }
            if begin != leg.shape.len() - 1 || !track.duration.is_finite() {
                return None;
            }
            track.legs.push(PreparedLeg {
                segments,
                destination: *leg.shape.last()?,
                // On short legs the ordinary arrival circle can include the origin.
                stop_radius_m: STOP_RADIUS_M.min((track.distance - leg_start) / 2.),
                end_m: track.distance,
                end_s: track.duration,
            });
        }
        Some(track)
    }
}

impl PreparedLeg {
    pub fn locate(&self, fix: Fix, previous: Option<Fix>, progress: f64) -> Option<Candidate> {
        let dt = previous.map_or(0., |p| (fix.timestamp_ms - p.timestamp_ms) as f64 / 1000.);
        // After a gap the speed at the exit is a poor estimate of the journey.
        let speed = fix
            .speed_mps
            .filter(|s| dt <= RECENT_SECONDS && (0.0..=80.).contains(s));
        let predicted = progress + speed.unwrap_or(0.) * dt;
        // The first fix can join an existing route. After that, only consider
        // reachable segments, expanding the window during signal loss.
        let ahead = if previous.is_none() {
            // Near the origin, prefer the start even if a later branch of a
            // loop is a slightly closer match to a noisy first observation.
            if self.segments[0].origin.distance_m(fix.position) <= self.stop_radius_m {
                START_WINDOW_M
            } else {
                self.end_m
            }
        } else {
            progress + START_WINDOW_M + (2. * speed.unwrap_or(UNKNOWN_SPEED_MPS) + 6.) * dt
        };
        let behind = progress - BACKTRACK_M;
        let first = self
            .segments
            .partition_point(|s| s.start_m + s.length < behind);
        let radius = (fix.accuracy_m * 2.5).max(30.);
        let uncertainty = if speed.is_some() {
            12. + dt * 2.
        } else {
            25. + dt * 14.
        };
        let mut best = None;
        let mut score = f64::INFINITY;
        for s in &self.segments[first..] {
            if s.start_m > ahead {
                break;
            }
            let offset = Vector::between(s.origin, fix.position, s.longitude_scale);
            let fraction = (offset.dot(s.vector) / s.vector.dot(s.vector)).clamp(0., 1.);
            let along = s.start_m + fraction * s.length;
            if along < behind || along > ahead {
                continue;
            }
            let error = Vector(
                offset.0 - fraction * s.vector.0,
                offset.1 - fraction * s.vector.1,
            );
            let mut cost = error.dot(error);
            if cost > radius * radius {
                continue;
            }
            if let Some(prev) = previous {
                // Similar positions on a loop may be far apart along the road.
                cost += ((along - predicted) * fix.accuracy_m.max(5.) / uncertainty).powi(2);
                let movement = Vector::between(prev.position, fix.position, s.longitude_scale);
                let displacement = movement.dot(movement).sqrt();
                if dt <= RECENT_SECONDS && displacement > 2. * fix.accuracy_m.max(4.) {
                    cost += 5. * (1. - movement.dot(s.vector) / (displacement * s.length));
                }
            }
            if cost < score {
                score = cost;
                best = Some(Candidate {
                    index: s.index,
                    fraction,
                    step: s.step,
                    along,
                    elapsed: s.start_s + fraction * s.duration,
                });
            }
        }
        best
    }
}
