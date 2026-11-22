//! Failing-first tests for the pure waypoint-following decision core.

use keystone::math3d::Vec3;
use keystone::navigation_core::{advance, remaining_distance};

fn route() -> Vec<Vec3> {
    vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)]
}

#[test]
fn advance_skips_reached_waypoints() {
    let path = route();
    let decision = advance(0, &path, 3.0, 0.12, Vec3::ZERO).unwrap();
    assert_eq!(decision.index, 1, "the first waypoint is within arrive radius");
    assert!(!decision.done);
    assert!((decision.wish.x - 3.0).abs() < 1e-12, "wish speed is the configured speed");

    // A position at waypoint 1 is far from waypoint 0 (distance 1), so the
    // cursor only advances when starting from an already-reached waypoint.
    let decision = advance(0, &path, 3.0, 0.12, Vec3::new(1.0, 0.0, 0.0)).unwrap();
    assert_eq!(decision.index, 0);
    assert!((decision.wish.x + 3.0).abs() < 1e-12);
}

#[test]
fn advance_finishes_at_the_end_and_rejects_bad_facts() {
    let path = route();
    let decision = advance(3, &path, 3.0, 0.12, Vec3::new(2.0, 0.0, 0.0)).unwrap();
    assert!(decision.done);
    assert_eq!(decision.wish, Vec3::ZERO);
    assert_eq!(advance(2, &path, 3.0, 0.12, Vec3::new(2.0, 0.0, 0.0)).unwrap().index, 3);

    assert!(advance(0, &path, 0.0, 0.12, Vec3::ZERO).is_err());
    assert!(advance(0, &path, 3.0, -1.0, Vec3::ZERO).is_err());
    assert!(advance(0, &path, 3.0, 0.12, Vec3::new(f64::NAN, 0.0, 0.0)).is_err());
}

#[test]
fn remaining_distance_is_pure_and_monotonic() {
    let path = route();
    let at_start = remaining_distance(0, &path, Vec3::ZERO).unwrap();
    let later = remaining_distance(1, &path, Vec3::new(1.0, 0.0, 0.0)).unwrap();
    assert!((at_start - 2.0).abs() < 1e-12);
    assert!((later - 1.0).abs() < 1e-12);
    assert!(later < at_start);
    assert_eq!(remaining_distance(3, &path, Vec3::ZERO).unwrap(), 0.0);
}
