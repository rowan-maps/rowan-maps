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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ManeuverKind {
    Continue,
    Straight,
    SlightRight,
    Right,
    SharpRight,
    UTurnRight,
    UTurnLeft,
    SharpLeft,
    Left,
    SlightLeft,
    RampRight,
    RampLeft,
    ExitRight,
    ExitLeft,
    KeepRight,
    KeepLeft,
    Merge,
    Roundabout,
    LeaveRoundabout,
    Ferry,
    LeaveFerry,
    Elevator,
    Stairs,
    Escalator,
    EnterBuilding,
    LeaveBuilding,
    ChangeLevel,
    Park,
}

// Valhalla 3.9.3 directions.proto, DirectionsLeg.Maneuver.Type.
// Never infer a turn direction from an unknown code.
impl From<u32> for ManeuverKind {
    fn from(code: u32) -> Self {
        use ManeuverKind::*;
        match code {
            9 => SlightRight,
            10 => Right,
            11 => SharpRight,
            12 => UTurnRight,
            13 => UTurnLeft,
            14 => SharpLeft,
            15 => Left,
            16 => SlightLeft,
            17 | 22 => Straight,
            18 => RampRight,
            19 => RampLeft,
            20 => ExitRight,
            21 => ExitLeft,
            23 | 37 => KeepRight,
            24 | 38 => KeepLeft,
            25 => Merge,
            26 => Roundabout,
            27 => LeaveRoundabout,
            28 => Ferry,
            29 => LeaveFerry,
            39 => Elevator,
            40 => Stairs,
            41 => Escalator,
            42 => EnterBuilding,
            43 => LeaveBuilding,
            44 => ChangeLevel,
            45 => Park,
            _ => Continue,
        }
    }
}

#[derive(uniffi::Record)]
pub struct RouteStep {
    /// Inclusive index in the leg's shape. The next step starts here.
    pub end_index: u32,
    pub duration_s: f64,
    /// Distance from the route origin to the end of this step, across legs.
    pub end_distance_m: f64,
    /// Action at the beginning of this step and the road entered.
    pub maneuver: ManeuverKind,
    pub street: Option<String>,
    pub exit_number: Option<u32>,
}

#[derive(uniffi::Record)]
pub struct RouteLeg {
    pub shape: Vec<Coordinates>,
    pub steps: Vec<RouteStep>,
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
    build_request(request, false)
}

#[uniffi::export]
pub fn route_choices_request(request: &RouteRequest) -> Result<String, RouteError> {
    build_request(request, true)
}

fn build_request(request: &RouteRequest, alternatives: bool) -> Result<String, RouteError> {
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
    let mut query = json!({
        "locations":locations, "costing":mode, "costing_options":{(mode):options},
        "units":"kilometers","shape_format":"polyline6","directions_type":"maneuvers"
    });
    // Valhalla only supports alternatives between two locations.
    if alternatives && request.stops.len() == 2 {
        query["alternates"] = json!(2);
    }
    Ok(query.to_string())
}

#[derive(Deserialize)]
struct Response {
    trip: Trip,
    #[serde(default)]
    alternates: Vec<Alternative>,
}

#[derive(Deserialize)]
struct Alternative {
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
    maneuvers: Vec<Maneuver>,
}

#[derive(Deserialize)]
struct Maneuver {
    #[serde(rename = "type", default)]
    kind: u32,
    #[serde(default)]
    street_names: Vec<String>,
    roundabout_exit_count: Option<u32>,
    begin_shape_index: u32,
    end_shape_index: u32,
    time: f64,
}

fn checked_steps(
    mut maneuvers: Vec<Maneuver>,
    shape: &[Coordinates],
    duration: f64,
    distance: &mut f64,
) -> Result<Vec<RouteStep>, RouteError> {
    // Valhalla appends a zero-length arrival at the final shape vertex.
    let arrival = maneuvers.pop().ok_or(RouteError::InvalidResponse)?;
    if arrival.end_shape_index as usize != shape.len() - 1
        || arrival.begin_shape_index != arrival.end_shape_index
        || arrival.time != 0.
    {
        return Err(RouteError::InvalidResponse);
    }
    let mut steps = Vec::with_capacity(maneuvers.len());
    let mut begin = 0;
    let mut seconds = 0.;
    for m in maneuvers {
        if m.begin_shape_index != begin || m.end_shape_index <= begin || m.time < 0. {
            return Err(RouteError::InvalidResponse);
        }
        let points = shape
            .get(begin as usize..=m.end_shape_index as usize)
            .ok_or(RouteError::InvalidResponse)?;
        for pair in points.windows(2) {
            *distance += rowan_navigation::segment_length_m(pair[0].into(), pair[1].into());
        }
        begin = m.end_shape_index;
        seconds += m.time;
        steps.push(RouteStep {
            end_index: begin,
            duration_s: m.time,
            end_distance_m: *distance,
            maneuver: m.kind.into(),
            street: m
                .street_names
                .into_iter()
                .find(|name| !name.trim().is_empty()),
            exit_number: m.roundabout_exit_count.filter(|n| *n > 0),
        });
    }
    if begin != arrival.end_shape_index
        || (seconds - duration).abs() > 0.001 * (steps.len() + 1) as f64
    {
        return Err(RouteError::InvalidResponse);
    }
    Ok(steps)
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
    let Response { trip, .. } =
        serde_json::from_str(&response).map_err(|_| RouteError::InvalidResponse)?;
    checked_route(request, trip)
}

#[uniffi::export]
pub fn route_choices(request: &RouteRequest, response: String) -> Result<Vec<Route>, RouteError> {
    request.validate()?;
    let Response { trip, alternates } =
        serde_json::from_str(&response).map_err(|_| RouteError::InvalidResponse)?;
    let mut routes = vec![checked_route(request, trip)?];
    for candidate in alternates {
        if let Ok(route) = checked_route(request, candidate.trip)
            && !routes.iter().any(|other| similar(other, &route))
        {
            routes.push(route);
            if routes.len() == 3 {
                break;
            }
        }
    }
    Ok(routes)
}

// Compare paths at equal fractions of travelled distance so extra shape
// vertices on the same road don't turn into a separate choice.
fn samples(leg: &RouteLeg) -> Vec<Position> {
    let lengths: Vec<_> = leg
        .shape
        .windows(2)
        .map(|p| Position::from(p[0]).distance_m(p[1].into()))
        .collect();
    let total: f64 = lengths.iter().sum();
    let mut points = Vec::new();
    let mut start = 0.;
    for (segment, length) in leg.shape.windows(2).zip(lengths) {
        let end = start + length;
        while points.len() < 32 && length > 0. {
            let target = total * (points.len() as f64 + 0.5) / 32.;
            if target > end {
                break;
            }
            let fraction = (target - start) / length;
            let interpolate = |a: i32, b: i32| {
                (f64::from(a) + (f64::from(b) - f64::from(a)) * fraction).round() as i32
            };
            points.push(Position {
                lon_e7: interpolate(segment[0].lon_e7, segment[1].lon_e7),
                lat_e7: interpolate(segment[0].lat_e7, segment[1].lat_e7),
            });
        }
        start = end;
    }
    points
}

fn similar(a: &Route, b: &Route) -> bool {
    a.summary.has_toll == b.summary.has_toll
        && a.summary.has_ferry == b.summary.has_ferry
        && a.legs.iter().zip(&b.legs).all(|(a, b)| {
            samples(a)
                .into_iter()
                .zip(samples(b))
                .filter(|(p, q)| p.distance_m(*q) > 35.)
                .count()
                < 4
        })
}

fn checked_route(request: &RouteRequest, trip: Trip) -> Result<Route, RouteError> {
    if trip.status != 0 || trip.units != "kilometers" || trip.legs.len() + 1 != request.stops.len()
    {
        return Err(RouteError::InvalidResponse);
    }
    let summary = trip.summary.checked(request)?;
    let mut legs = Vec::with_capacity(trip.legs.len());
    let mut offset = 0.;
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
        let steps = checked_steps(leg.maneuvers, &shape, summary.duration_s, &mut offset)?;
        legs.push(RouteLeg {
            shape,
            summary,
            steps,
        });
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
