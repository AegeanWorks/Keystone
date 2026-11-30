//! Wave 38 peer-review hardening contracts (failing-first, CPU-only).

use keystone as k;
use k::projectile_ballistics::{BallisticRuntime, BallisticSettings};
use k::weather_zones::{WeatherRuntime, WeatherSettings, WeatherZone};
use serde_json::json;

#[test]
fn ballistics_step_is_atomic_on_rejected_update() {
    let settings = BallisticSettings::new(8, 0.0, 0.0, f64::MAX).unwrap();
    let mut runtime = BallisticRuntime::new(settings);
    runtime.spawn(0.0, 0.0, 0.0, 1.0, f64::MAX, 0.0).unwrap();
    let before = runtime.to_json();
    assert!(runtime.step(2.0).is_err(), "y velocity overflow must reject the step");
    assert_eq!(runtime.to_json(), before, "a rejected step must leave no partial mutation");
}

#[test]
fn ballistics_speed_cap_survives_f64_extremes() {
    let mut small = BallisticRuntime::new(BallisticSettings::new(8, -9.81, 0.0, 1.0e-201).unwrap());
    assert!(small.spawn(0.0, 0.0, 0.0, 1.0e-200, 0.0, 0.0).is_err(),
        "a velocity above a tiny cap must be rejected without squared underflow");
    let mut large = BallisticRuntime::new(BallisticSettings::new(8, -9.81, 0.0, 1.0e308).unwrap());
    assert!(large.spawn(0.0, 0.0, 0.0, 1.0e200, 0.0, 0.0).is_ok(),
        "a velocity below a huge cap must be accepted without squared overflow");
}

#[test]
fn weather_containment_rejects_radius_overflow() {
    let mut runtime = WeatherRuntime::new(WeatherSettings::new(4, 1.0).unwrap()).unwrap();
    runtime.add(WeatherZone {
        id: 1, x: 0.0, y: 0.0, z: 0.0, radius: 1.0e200, rain: 1.0, wind: 1.0,
    }).unwrap();
    runtime.sample(2.0e200, 0.0, 0.0).unwrap();
    assert_eq!(runtime.rain(), 0.0, "a point beyond the radius must not be contained");
    assert_eq!(runtime.wind(), 0.0);
}

#[test]
fn ballistics_restore_requires_contiguous_ids() {
    let mut runtime = BallisticRuntime::new(BallisticSettings::new(8, -9.81, 0.01, 100.0).unwrap());
    runtime.spawn(0.0, 0.0, 0.0, 1.0, 0.0, 0.0).unwrap();
    let mut snapshot = runtime.to_json();
    snapshot["projectiles"][0]["id"] = json!(0);
    assert!(BallisticRuntime::from_json(&snapshot).is_err(),
        "spawn only mints ids starting at 1");
}
