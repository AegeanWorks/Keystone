//! Deterministic editor transform snapping contracts.

use keystone::editor_snapping::{SnapSettings, SnappedTransform};
use keystone::math3d::Vec3;
use serde_json::json;

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

#[test]
fn snap_settings_validate_finite_positive_steps() {
    assert!(SnapSettings::new(0.0, 15.0, 0.5).is_err());
    assert!(SnapSettings::new(0.25, -1.0, 0.5).is_err());
    assert!(SnapSettings::new(f64::NAN, 15.0, 0.5).is_err());
    assert!(SnapSettings::new(0.25, 15.0, f64::INFINITY).is_err());
    let settings = SnapSettings::new(0.25, 15.0, 0.5).unwrap();
    assert_eq!(settings.translation_step, 0.25);
    assert_eq!(settings.rotation_step_degrees, 15.0);
    assert_eq!(settings.scale_step, 0.5);
}

#[test]
fn translation_and_scale_snap_deterministically_without_negative_zero() {
    let settings = SnapSettings::new(0.25, 15.0, 0.5).unwrap();
    let position = settings.snap_position(Vec3::new(1.13, -1.13, 0.01)).unwrap();
    assert!(close(position.x, 1.25));
    assert!(close(position.y, -1.25));
    assert!(close(position.z, 0.0));
    assert!(!position.z.is_sign_negative());

    let scale = settings.snap_scale(Vec3::new(1.24, 1.26, -0.01)).unwrap();
    assert!(close(scale.x, 1.0));
    assert!(close(scale.y, 1.5));
    assert!(close(scale.z, 0.0));
}

#[test]
fn rotation_snaps_and_wraps_into_zero_to_360() {
    let settings = SnapSettings::new(0.25, 15.0, 0.5).unwrap();
    let euler = settings.snap_euler_degrees(Vec3::new(359.0, -8.0, 22.0)).unwrap();
    assert!(close(euler.x, 0.0));
    assert!(close(euler.y, 345.0));
    assert!(close(euler.z, 15.0));
}

#[test]
fn snapping_rejects_non_finite_transforms() {
    let settings = SnapSettings::default();
    assert!(settings.snap_position(Vec3::new(f64::NAN, 0.0, 0.0)).is_err());
    assert!(settings.snap_euler_degrees(Vec3::new(0.0, f64::INFINITY, 0.0)).is_err());
    assert!(settings.snap_scale(Vec3::new(0.0, 0.0, f64::NAN)).is_err());
}

#[test]
fn snapped_transform_preserves_all_three_components() {
    let settings = SnapSettings::new(0.25, 15.0, 0.5).unwrap();
    let snapped = settings.snap_transform(
        Vec3::new(1.13, -1.13, 0.01),
        Vec3::new(359.0, -8.0, 22.0),
        Vec3::new(1.24, 1.26, -0.01),
    ).unwrap();
    assert_eq!(snapped, SnappedTransform {
        position: Vec3::new(1.25, -1.25, 0.0),
        euler_degrees: Vec3::new(0.0, 345.0, 15.0),
        scale: Vec3::new(1.0, 1.5, 0.0),
    });
}

#[test]
fn settings_round_trip_through_json_and_reject_malformed_values() {
    let settings = SnapSettings::new(0.125, 30.0, 0.25).unwrap();
    let value = settings.to_json();
    assert_eq!(SnapSettings::from_json(&value).unwrap(), settings);
    assert!(SnapSettings::from_json(&json!({"translation_step": 0})).is_err());
    assert!(SnapSettings::from_json(&json!({"rotation_step_degrees": -5})).is_err());
    assert!(SnapSettings::from_json(&json!({"scale_step": null})).is_err());
}
