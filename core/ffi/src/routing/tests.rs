use super::*;

fn request() -> RouteRequest {
    RouteRequest {
        stops: vec![
            Coordinates {
                lon_e7: 0,
                lat_e7: 0,
            },
            Coordinates {
                lon_e7: 10_000,
                lat_e7: 0,
            },
        ],
        mode: TravelMode::Car,
        tolls: RoutePolicy::Avoid,
        ferries: RoutePolicy::Forbid,
    }
}

fn response() -> serde_json::Value {
    let summary = json!({"length":0.111,"time":15.5,"has_toll":true,"has_ferry":false});
    json!({"trip":{"status":0,"units":"kilometers","summary":summary,
    "legs":[{"shape":"???o}@","summary":summary,"maneuvers":[
        {"begin_shape_index":0,"end_shape_index":1,"time":15.5},
        {"begin_shape_index":1,"end_shape_index":1,"time":0}
    ]}]}})
}

#[test]
fn maneuvers_keep_the_street_and_distance_along_the_shape() {
    let mut data = response();
    let leg = &mut data["trip"]["legs"][0];
    leg["shape"] = json!("??o}@o}@n}@?");
    leg["maneuvers"] = json!([
        {"type":1,"begin_shape_index":0,"end_shape_index":1,"time":10.0},
        {"type":10,"begin_shape_index":1,"end_shape_index":2,"street_names":["Потёмкинская улица"],"time":5.5},
        {"type":4,"begin_shape_index":2,"end_shape_index":2,"time":0}
    ]);
    let route = route_result(&request(), data.to_string()).unwrap();
    let steps = &route.legs[0].steps;
    assert_eq!(steps[1].maneuver, ManeuverKind::Right);
    assert_eq!(steps[1].street.as_deref(), Some("Потёмкинская улица"));
    assert!((steps[0].end_distance_m - 157.25).abs() < 0.1);
    assert!((steps[1].end_distance_m - 268.45).abs() < 0.1);
}

#[test]
fn requires_maneuvers_covering_the_shape() {
    let query: serde_json::Value =
        serde_json::from_str(&route_choices_request(&request()).unwrap()).unwrap();
    assert_eq!(query["directions_type"], "maneuvers");
    for (begin, end, time) in [
        (1, 1, 15.5),
        (0, 3, 15.5),
        (0, 0, 15.5),
        (0, 1, -1.),
        (0, 1, 99.),
    ] {
        let mut data = response();
        data["trip"]["legs"][0]["maneuvers"][0] =
            json!({"begin_shape_index":begin,"end_shape_index":end,"time":time});
        assert!(route_result(&request(), data.to_string()).is_err());
    }
}

#[test]
fn choices_skip_duplicates_and_forbidden_alternatives() {
    let mut data = response();
    let mut forbidden = response();
    forbidden["trip"]["summary"]["has_ferry"] = json!(true);
    let mut other = response();
    other["trip"]["legs"][0]["shape"] = json!("??o}@o}@n}@?");
    other["trip"]["legs"][0]["maneuvers"] = json!([
        {"begin_shape_index":0,"end_shape_index":2,"time":15.5},
        {"begin_shape_index":2,"end_shape_index":2,"time":0}
    ]);
    data["alternates"] = json!([response(), forbidden, other]);
    let choices = route_choices(&request(), data.to_string()).unwrap();
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[1].legs[0].shape.len(), 3);
}

#[test]
fn preferences_are_not_hard_exclusions() {
    let mut input = request();
    let json: serde_json::Value = serde_json::from_str(&route_request(&input).unwrap()).unwrap();
    let options = &json["costing_options"]["auto"];
    assert_eq!(options["use_tolls"], 0);
    assert!(options.get("exclude_tolls").is_none());
    assert_eq!(options["exclude_ferries"], true);
    let route = route_result(&input, response().to_string()).unwrap();
    assert_eq!(route.summary.distance_m, 111);
    assert_eq!(route.summary.duration_s, 15.5);
    assert_eq!(route.legs[0].shape[1].lon_e7, 10_000);
    input.tolls = RoutePolicy::Forbid;
    assert!(matches!(
        route_result(&input, response().to_string()),
        Err(RouteError::Forbidden)
    ));
}

#[test]
fn checks_each_leg_even_when_trip_flags_look_safe() {
    let mut data = response();
    data["trip"]["legs"][0]["summary"]["has_ferry"] = json!(true);
    assert!(matches!(
        route_result(&request(), data.to_string()),
        Err(RouteError::Forbidden)
    ));
}

#[test]
fn rejects_malformed_and_truncated_routes() {
    for shape in ["", "??", "???", "???_", "???~~~~~~~~~@", "??!@"] {
        let mut data = response();
        data["trip"]["legs"][0]["shape"] = json!(shape);
        assert!(
            route_result(&request(), data.to_string()).is_err(),
            "{shape}"
        );
    }
    let mut input = request();
    input.stops[1].lon_e7 = 400_000;
    assert!(matches!(
        route_result(&input, response().to_string()),
        Err(RouteError::TooFar { stop: 1 })
    ));
    input.stops.insert(
        1,
        Coordinates {
            lon_e7: 10_000,
            lat_e7: 0,
        },
    );
    assert!(route_result(&input, response().to_string()).is_err());
}

#[test]
fn rejects_inconsistent_totals_and_empty_geometry() {
    let mut data = response();
    data["trip"]["summary"]["length"] = json!(5);
    assert!(route_result(&request(), data.to_string()).is_err());
    let mut data = response();
    data["trip"]["legs"][0]["shape"] = json!("????");
    let mut input = request();
    input.stops[1].lon_e7 = 5000;
    assert!(route_result(&input, data.to_string()).is_err());
}

#[test]
fn rejects_unusable_stops_before_calling_the_engine() {
    let mut input = request();
    input.stops[0].lat_e7 = 900_000_001;
    assert!(route_request(&input).is_err());
    input.stops.remove(0);
    assert!(route_request(&input).is_err());
}
