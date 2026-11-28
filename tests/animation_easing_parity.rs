//! Deterministic eased-interpolation contracts for animation tracks.

use keystone as k;
use k::animation::{Track, TrackValue};
use k::math3d::{Quat, Vec3};

const MODES: [&str; 4] = ["linear", "ease-in", "ease-out", "ease-in-out"];

fn track(mode: &str) -> Track {
    Track::new(
        vec![0.0, 2.0],
        vec![TrackValue::Vec(Vec3::ZERO), TrackValue::Vec(Vec3::new(2.0, 0.0, 0.0))],
        mode,
    ).unwrap()
}

fn x_at(track: &Track, time: f64) -> f64 {
    match track.sample(time).unwrap() {
        TrackValue::Vec(v) => v.x,
        _ => panic!("expected a Vec track"),
    }
}

#[test]
fn eased_modes_publish_exact_factor_curves() {
    assert_eq!(x_at(&track("linear"), 1.0), 1.0);
    assert_eq!(x_at(&track("ease-in"), 1.0), 0.5);
    assert_eq!(x_at(&track("ease-out"), 1.0), 1.5);
    assert_eq!(x_at(&track("ease-in-out"), 1.0), 1.0);
    assert_eq!(x_at(&track("ease-in"), 0.5), 0.125);
    assert_eq!(x_at(&track("ease-out"), 0.5), 0.875);
    assert_eq!(x_at(&track("ease-in-out"), 0.5), 0.3125);
}

#[test]
fn eased_tracks_keep_exact_endpoints_and_stay_monotonic() {
    for mode in MODES {
        let curve = track(mode);
        assert_eq!(x_at(&curve, -1.0), 0.0, "{mode} lower clamp");
        assert_eq!(x_at(&curve, 3.0), 2.0, "{mode} upper clamp");
        let mut previous = 0.0;
        for step in 0..=40 {
            let value = x_at(&curve, step as f64 / 10.0);
            assert!(value >= previous, "{mode} regressed at {step}");
            previous = value;
        }
    }
}

#[test]
fn quaternion_tracks_ease_the_slerp_factor() {
    let times = vec![0.0, 2.0];
    let values = vec![
        TrackValue::Quat(Quat::IDENTITY),
        TrackValue::Quat(Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap()),
    ];
    let linear = Track::new(times.clone(), values.clone(), "linear").unwrap();
    let eased = Track::new(times, values, "ease-in").unwrap();
    let angle = |q: Quat| {
        let rotated = q.rotate(Vec3::RIGHT).unwrap();
        rotated.dot(Vec3::RIGHT).clamp(-1.0, 1.0).acos()
    };
    let linear_angle = match linear.sample(1.0).unwrap() { TrackValue::Quat(q) => angle(q), _ => panic!() };
    let eased_angle = match eased.sample(1.0).unwrap() { TrackValue::Quat(q) => angle(q), _ => panic!() };
    assert!(linear_angle > eased_angle);
}

#[test]
fn unknown_interpolation_modes_are_rejected() {
    assert!(Track::new(vec![0.0, 1.0], vec![TrackValue::Vec(Vec3::ZERO); 2], "bogus").is_err());
    for mode in MODES {
        assert!(Track::new(vec![0.0, 1.0], vec![TrackValue::Vec(Vec3::ZERO); 2], mode).is_ok());
    }
}

#[test]
fn eased_interpolation_survives_json_round_trip() {
    for mode in MODES {
        let curve = track(mode);
        let decoded = Track::from_json(&curve.to_json()).unwrap();
        assert_eq!(decoded, curve, "{mode} document changed");
        assert_eq!(x_at(&decoded, 1.0), x_at(&curve, 1.0));
    }
}
