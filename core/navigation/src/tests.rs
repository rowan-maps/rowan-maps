use super::*;

// Local metres around 60° N. One second between observations unless specified.
fn point(x: i32, y: i32) -> Position {
    Position {
        lon_e7: 300_000_000 + 180 * x,
        lat_e7: 600_000_000 + 90 * y,
    }
}

fn fix(t: u64, x: i32, y: i32) -> Fix {
    Fix {
        position: point(x, y),
        timestamp_ms: t * 1000,
        accuracy_m: 5.,
        speed_mps: Some(10.),
    }
}

fn leg(points: &[(i32, i32)]) -> Leg {
    let shape: Vec<_> = points.iter().map(|&(x, y)| point(x, y)).collect();
    let steps = shape
        .windows(2)
        .enumerate()
        .map(|(i, p)| Step {
            end_index: i + 1,
            duration_s: p[0].distance_m(p[1]) / 10.,
        })
        .collect();
    Leg { shape, steps }
}

fn straight() -> Navigation {
    Navigation::new(vec![leg(&[(0, 0), (100, 0), (500, 0)])]).unwrap()
}

#[test]
fn time_is_interpolated_within_each_maneuver() {
    let mut path = leg(&[(0, 0), (40, 0), (100, 0), (200, 0)]);
    path.steps = vec![
        Step {
            end_index: 2,
            duration_s: 60.,
        },
        Step {
            end_index: 3,
            duration_s: 10.,
        },
    ];
    let mut nav = Navigation::new(vec![path]).unwrap();
    nav.update(fix(0, 0, 0));
    let p = nav.update(fix(5, 50, 0));
    assert_eq!(p.step_index, 0);
    assert_eq!(p.segment_index, 1);
    assert!((p.segment_fraction - 1. / 6.).abs() < 0.001);
    assert!((p.remaining_s - 40.).abs() < 0.1);
    assert!((p.remaining_m - 150.).abs() < 1.);
    assert_eq!(nav.update(fix(12, 120, 0)).step_index, 1);
}

#[test]
fn recovers_after_a_tunnel_but_does_not_skip_an_unseen_stop() {
    let mut nav = straight();
    nav.update(fix(0, 0, 0));
    let after = nav.update(fix(30, 300, 0));
    assert_eq!(after.status, Status::Tracking);
    assert!((after.remaining_m - 200.).abs() < 1.);
    let mut via =
        Navigation::new(vec![leg(&[(0, 0), (100, 0)]), leg(&[(100, 0), (500, 0)])]).unwrap();
    via.update(fix(0, 0, 0));
    let p = via.update(fix(30, 300, 0));
    assert_eq!(p.leg_index, 0);
    assert_ne!(p.status, Status::Tracking);
}

#[test]
fn jitter_and_stale_points_cannot_advance_or_rewind_the_route() {
    let mut nav = straight();
    nav.update(fix(0, 0, 0));
    let before = nav.update(fix(5, 50, 0));
    let jump = nav.update(fix(6, 180, 0));
    assert_eq!(jump.traveled_m, before.traveled_m);
    assert_eq!(jump.segment_fraction, before.segment_fraction);
    assert_eq!(jump.status, Status::Uncertain);
    let bad = nav.update(Fix {
        accuracy_m: 80.,
        ..fix(8, 80, 0)
    });
    assert_eq!(bad.traveled_m, before.traveled_m);
    assert_eq!(nav.update(fix(7, 70, 0)).traveled_m, before.traveled_m);
    assert_eq!(nav.update(fix(9, 49, 0)).traveled_m, before.traveled_m);
    assert_eq!(nav.update(fix(10, 100, 0)).status, Status::Tracking);
}

#[test]
fn confirms_deviation_and_recovers() {
    let mut nav = straight();
    nav.update(fix(0, 0, 0));
    for t in 1..=3 {
        let p = nav.update(fix(t, t as i32 * 10, 120));
        assert_eq!(
            p.status,
            if t == 3 {
                Status::OffRoute
            } else {
                Status::Uncertain
            }
        );
        assert_eq!(p.traveled_m, 0.);
    }
    assert_eq!(nav.update(fix(4, 40, 0)).status, Status::Tracking);
}

#[test]
fn nearby_future_stop_and_out_and_back_keep_their_order() {
    let mut nav = Navigation::new(vec![
        leg(&[(0, 0), (200, 0), (200, 10), (0, 10)]),
        leg(&[(0, 10), (200, 10)]),
    ])
    .unwrap();
    for i in 0..=20 {
        assert_eq!(nav.update(fix(i, i as i32 * 10, 0)).leg_index, 0)
    }
    for i in 21..=41 {
        nav.update(fix(i, (41 - i) as i32 * 10, 10));
    }
    let p = nav.update(fix(42, 10, 10));
    assert_eq!(p.leg_index, 1);
    assert!((p.remaining_m - 190.).abs() < 1.);
    assert_ne!(nav.update(fix(61, 200, 10)).status, Status::Arrived);
    let end = nav.update(fix(62, 200, 10));
    assert_eq!(end.status, Status::Arrived);
    assert_eq!(end.segment_fraction, 1.);
    assert_eq!((end.remaining_m, end.remaining_s), (0., 0.));
    assert_eq!(nav.update(fix(63, 0, 0)).status, Status::Arrived);
}

#[test]
fn starting_midway_requires_confirmation_but_a_nearby_finish_cannot_steal_the_start() {
    let mut nav = straight();
    assert_eq!(nav.update(fix(0, 300, 0)).status, Status::Uncertain);
    let p = nav.update(fix(1, 310, 0));
    assert_eq!(p.status, Status::Tracking);
    assert!((p.traveled_m - 310.).abs() < 1.);

    let mut nav = Navigation::new(vec![leg(&[(0, 0), (200, 0), (200, 10), (0, 10)])]).unwrap();
    for i in 0..3 {
        let progress = nav.update(fix(i, 0, 9));
        assert!(progress.traveled_m < 1.);
        assert_eq!(progress.status, Status::Tracking);
    }
}

#[test]
fn speed_at_tunnel_exit_does_not_limit_the_entire_gap() {
    let mut nav = straight();
    nav.update(fix(0, 0, 0));
    let p = nav.update(Fix {
        speed_mps: Some(0.),
        ..fix(20, 350, 0)
    });
    assert_eq!(p.status, Status::Tracking);
    assert!((p.remaining_m - 150.).abs() < 1.);
}

#[test]
fn noisy_crossing_without_speed_keeps_the_correct_branch() {
    let mut nav = Navigation::new(vec![leg(&[
        (-100, -100),
        (100, 100),
        (100, -100),
        (-100, 100),
    ])])
    .unwrap();
    for i in 0..=20 {
        let x = i * 10 - 100;
        let p = nav.update(Fix {
            speed_mps: None,
            ..fix(i as u64, x, x + if i % 2 == 0 { 4 } else { -4 })
        });
        assert_eq!(p.status, Status::Tracking);
        assert!((p.traveled_m - f64::from(i) * 10. * 2f64.sqrt()).abs() < 8.);
    }
}

#[test]
fn waiting_at_the_start_of_a_short_leg_is_not_arrival() {
    let mut nav = Navigation::new(vec![leg(&[(0, 0), (10, 0)])]).unwrap();
    for i in 0..3 {
        assert_eq!(nav.update(fix(i, 0, 0)).status, Status::Tracking);
    }
    assert_eq!(nav.update(fix(3, 10, 0)).status, Status::Tracking);
    assert_eq!(nav.update(fix(4, 10, 0)).status, Status::Arrived);
}

#[test]
fn invalid_shapes_and_timing_are_rejected() {
    assert!(Navigation::new(vec![]).is_none());
    assert!(Navigation::new(vec![leg(&[(0, 0), (0, 0)])]).is_none());
    for (end_index, duration_s) in [(0, 1.), (2, 1.), (1, -1.), (1, f64::NAN)] {
        let mut path = leg(&[(0, 0), (1, 0)]);
        path.steps[0] = Step {
            end_index,
            duration_s,
        };
        assert!(Navigation::new(vec![path]).is_none());
    }
}
