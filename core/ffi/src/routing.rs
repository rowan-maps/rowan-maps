//! Shared contract around the platform's offline Valhalla actor.
use super::Coordinates;
use rowan_features::Position;
use serde::Deserialize;
use serde_json::json;

#[cfg(test)]
mod tests;

const SNAP_METERS: u32 = 100;

#[derive(Clone, Copy, uniffi::Enum)]
pub enum TravelMode {
    Car,
    Bicycle,
    Walking,
}

#[derive(Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RoutePolicy {
    Allow,
    Avoid,
    Forbid,
}

#[derive(uniffi::Record)]
pub struct RouteRequest {
    /// Origin, optional intermediate stops, and destination, in travel order.
    pub stops: Vec<Coordinates>,
    pub mode: TravelMode,
    pub tolls: RoutePolicy,
    pub ferries: RoutePolicy,
}

#[derive(uniffi::Record)]
pub struct RouteSummary {
    pub distance_m: u32,
    pub duration_s: f64,
    pub has_toll: bool,
    pub has_ferry: bool,
}

#[derive(uniffi::Record)]
pub struct RouteLeg {
    pub shape: Vec<Coordinates>,
    pub summary: RouteSummary,
}

#[derive(uniffi::Record)]
pub struct Route {
    pub legs: Vec<RouteLeg>,
    pub summary: RouteSummary,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum RouteError {
    #[error("Invalid route stops")]
    InvalidStops,
    #[error("Invalid Valhalla route")]
    InvalidResponse,
    #[error("Route violates a mandatory exclusion")]
    Forbidden,
    #[error("Route too far from stop {stop}")]
    TooFar { stop: u32 },
}

impl RouteRequest {
    fn validate(&self) -> Result<(), RouteError> {
        let limit = match self.mode {
            TravelMode::Car => 20,
            TravelMode::Bicycle | TravelMode::Walking => 50,
        };
        if !(2..=limit).contains(&self.stops.len())
            || self.stops.iter().any(|&p| !Position::from(p).is_valid())
            || self.stops.windows(2).any(|p| p[0] == p[1])
        {
            return Err(RouteError::InvalidStops);
        }
        Ok(())
    }
}

#[uniffi::export]
pub fn route_request(request: &RouteRequest) -> Result<String, RouteError> {
    request.validate()?;
    let mode = match request.mode {
        TravelMode::Car => "auto",
        TravelMode::Bicycle => "bicycle",
        TravelMode::Walking => "pedestrian",
    };
    let locations: Vec<_> = request
        .stops
        .iter()
        .map(|p| {
            json!({
                "type":"break", "search_cutoff":SNAP_METERS,
                "lon":f64::from(p.lon_e7)/1e7, "lat":f64::from(p.lat_e7)/1e7
            })
        })
        .collect();
    let mut options = json!({});
    for (policy, prefer, exclude) in [
        (request.tolls, "use_tolls", "exclude_tolls"),
        (request.ferries, "use_ferry", "exclude_ferries"),
    ] {
        match policy {
            RoutePolicy::Allow => (),
            RoutePolicy::Avoid => options[prefer] = json!(0),
            RoutePolicy::Forbid => options[exclude] = json!(true),
        }
    }
    Ok(json!({
        "locations":locations, "costing":mode, "costing_options":{(mode):options},
        "units":"kilometers","shape_format":"polyline6","directions_type":"none"
    })
    .to_string())
}

#[derive(Deserialize)]
struct Response {
    trip: Trip,
}

#[derive(Deserialize)]
struct Trip {
    status: u32,
    units: String,
    legs: Vec<Leg>,
    summary: Summary,
}

#[derive(Deserialize)]
struct Leg {
    shape: String,
    summary: Summary,
}

#[derive(Deserialize)]
struct Summary {
    length: f64,
    time: f64,
    has_toll: bool,
    has_ferry: bool,
}

impl Summary {
    fn checked(self, request: &RouteRequest) -> Result<RouteSummary, RouteError> {
        if (self.has_toll && request.tolls == RoutePolicy::Forbid)
            || (self.has_ferry && request.ferries == RoutePolicy::Forbid)
        {
            return Err(RouteError::Forbidden);
        }
        let meters = (self.length * 1000.).round();
        if !(1.0..=f64::from(u32::MAX)).contains(&meters) || self.time < 0. {
            return Err(RouteError::InvalidResponse);
        }
        Ok(RouteSummary {
            distance_m: meters as u32,
            duration_s: self.time,
            has_toll: self.has_toll,
            has_ferry: self.has_ferry,
        })
    }
}

// Polyline6 encodes signed deltas in latitude, longitude order. Bound each
// varint before converting the accumulated microdegrees to Rowan E7.
fn delta(bytes: &mut std::str::Bytes<'_>) -> Option<i64> {
    let mut value = 0i64;
    for shift in (0..30).step_by(5) {
        let chunk = bytes.next()?.checked_sub(63)?;
        if chunk > 63 {
            return None;
        }
        value |= i64::from(chunk & 31) << shift;
        if chunk < 32 {
            return Some((value >> 1) ^ -(value & 1));
        }
    }
    None
}

fn decode_shape(encoded: &str) -> Option<Vec<Coordinates>> {
    let mut bytes = encoded.bytes();
    let (mut lat, mut lon) = (0i64, 0i64);
    let mut shape = Vec::new();
    while bytes.len() > 0 {
        lat += delta(&mut bytes)?;
        lon += delta(&mut bytes)?;
        let point = Position {
            lat_e7: (lat * 10).try_into().ok()?,
            lon_e7: (lon * 10).try_into().ok()?,
        };
        if !point.is_valid() {
            return None;
        }
        shape.push(point.into());
    }
    shape.windows(2).any(|p| p[0] != p[1]).then_some(shape)
}

#[uniffi::export]
pub fn route_result(request: &RouteRequest, response: String) -> Result<Route, RouteError> {
    request.validate()?;
    let Response { trip } =
        serde_json::from_str(&response).map_err(|_| RouteError::InvalidResponse)?;
    if trip.status != 0 || trip.units != "kilometers" || trip.legs.len() + 1 != request.stops.len()
    {
        return Err(RouteError::InvalidResponse);
    }
    let summary = trip.summary.checked(request)?;
    let mut legs = Vec::with_capacity(trip.legs.len());
    for (i, leg) in trip.legs.into_iter().enumerate() {
        let summary = leg.summary.checked(request)?;
        let shape = decode_shape(&leg.shape).ok_or(RouteError::InvalidResponse)?;
        // Returned locations echo the request. Only the shape gives the
        // actual point snapped to the graph, including both sides of a stop.
        for (index, point) in [(i, shape[0]), (i + 1, shape[shape.len() - 1])] {
            if Position::from(request.stops[index]).distance_m(point.into())
                > f64::from(SNAP_METERS)
            {
                return Err(RouteError::TooFar { stop: index as u32 });
            }
        }
        legs.push(RouteLeg { shape, summary });
    }
    // Trip and leg summaries are independently rounded to metres and
    // milliseconds. Allow one rounding unit per leg.
    let distance: u64 = legs.iter().map(|l| u64::from(l.summary.distance_m)).sum();
    let duration: f64 = legs.iter().map(|l| l.summary.duration_s).sum();
    if distance.abs_diff(u64::from(summary.distance_m)) > legs.len() as u64
        || (duration - summary.duration_s).abs() > 0.001 * (legs.len() + 1) as f64
        || summary.has_toll != legs.iter().any(|l| l.summary.has_toll)
        || summary.has_ferry != legs.iter().any(|l| l.summary.has_ferry)
    {
        return Err(RouteError::InvalidResponse);
    }
    Ok(Route { legs, summary })
}
