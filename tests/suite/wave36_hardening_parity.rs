//! Wave 36 peer-review hardening contracts (failing-first, CPU-only).
//!
//! Pins validated-input liveness, exact serialization and restore-invariant
//! validation for the wave 34 and 35 subsystems.

use keystone as k;
use k::ai_blackboard::{BlackboardRuntime, BlackboardSettings};
use k::camera_target_lock::{LockRuntime, LockSettings, LockTarget};
use k::crafting_station::{StationRuntime, StationSettings};
use k::particle_emitter_shapes::{EmitterRuntime, EmitterSettings, EmitterShape};
use k::replay_speed::SpeedSettings;
use k::terrain_erosion::{ErosionRuntime, ErosionSettings};
use serde_json::json;

#[test]
fn station_job_ids_are_unique_after_completions() {
    let mut runtime = StationRuntime::new(StationSettings::new(8, 1.0, 16).unwrap());
    let a = runtime.enqueue("a".into(), 0.01, "A".into(), 1).unwrap();
    let b = runtime.enqueue("b".into(), 0.01, "B".into(), 1).unwrap();
    let c = runtime.enqueue("c".into(), 2.0, "C".into(), 1).unwrap();
    runtime.step(1.0).unwrap();
    let d = runtime.enqueue("d".into(), 2.0, "D".into(), 1).unwrap();
    assert_ne!(d, a, "job ids must never be reused while a job is live");
    assert_ne!(d, b, "job ids must never be reused while a job is live");
    assert_ne!(d, c, "job ids must never be reused while a job is live");
    runtime.step(2.0).unwrap();
    let items: Vec<&str> = runtime.outputs().iter().map(|(item, _)| item.as_str()).collect();
    assert!(items.contains(&"C"), "completed C must survive: {items:?}");
    assert!(items.contains(&"D"), "live D must complete: {items:?}");
}

#[test]
fn camera_snapshot_round_trips_extreme_valid_values() {
    let settings = LockSettings::new(16, 0.0, f64::MAX).unwrap();
    let snapshot = settings.to_json();
    assert!(snapshot["max_distance"].as_f64().is_some(),
        "a validated finite setting must never serialize as null");
    assert_eq!(LockSettings::from_json(&snapshot).unwrap(), settings);
    let mut runtime = LockRuntime::new(settings);
    runtime.add(LockTarget { id: 1, x: f64::MAX, y: f64::MAX, z: f64::MAX }).unwrap();
    let state = runtime.to_json();
    assert_eq!(LockRuntime::from_json(&state).unwrap().to_json(), state);
}

#[test]
fn camera_serialization_is_exact() {
    let settings = LockSettings::new(16, 0.123456789, 50.123456789).unwrap();
    assert_eq!(LockSettings::from_json(&settings.to_json()).unwrap(), settings);
}

#[test]
fn blackboard_restore_rejects_corrupt_snapshots() {
    let settings = BlackboardSettings::new(8, 8).unwrap();
    let mut runtime = BlackboardRuntime::new(settings);
    runtime.write("k".to_string(), 1.0, 10).unwrap();
    runtime.step(0.1).unwrap();

    let mut duplicate = runtime.to_json();
    let entry = duplicate["values"][0].clone();
    duplicate["values"].as_array_mut().unwrap().push(entry);
    assert!(BlackboardRuntime::from_json(&duplicate).is_err(),
        "duplicate keys must be rejected on restore");

    let mut future_event = runtime.to_json();
    future_event["events"][0]["tick"] = json!(u64::MAX);
    assert!(BlackboardRuntime::from_json(&future_event).is_err(),
        "an event from the future must be rejected on restore");

    let mut missing = runtime.to_json();
    missing.as_object_mut().unwrap().remove("values");
    assert!(BlackboardRuntime::from_json(&missing).is_err(),
        "a truncated snapshot must be rejected");
}

#[test]
fn station_restore_rejects_duplicate_ids_and_over_cap_outputs() {
    let mut runtime = StationRuntime::new(StationSettings::new(8, 1.0, 2).unwrap());
    runtime.enqueue("a".into(), 1.0, "A".into(), 1).unwrap();

    let mut duplicate = runtime.to_json();
    let job = duplicate["jobs"][0].clone();
    duplicate["jobs"].as_array_mut().unwrap().push(job);
    assert!(StationRuntime::from_json(&duplicate).is_err(),
        "duplicate job ids must be rejected on restore");

    let mut over_cap = runtime.to_json();
    over_cap["outputs"] = json!([
        {"item": "A", "count": 1},
        {"item": "B", "count": 2},
        {"item": "C", "count": 3}
    ]);
    assert!(StationRuntime::from_json(&over_cap).is_err(),
        "over-capacity outputs must be rejected, not silently evicted");
}

#[test]
fn erosion_restore_validates_f32_range_and_schema() {
    let runtime = ErosionRuntime::new(ErosionSettings::new(4, 4, 1, 0.2, 0.05).unwrap()).unwrap();

    let mut overflow = runtime.to_json();
    overflow["heights"][0] = json!(1.0e300);
    assert!(ErosionRuntime::from_json(&overflow).is_err(),
        "a height beyond f32 range must be rejected");

    let mut wrong_schema = runtime.to_json();
    wrong_schema["schema"] = json!(2);
    assert!(ErosionRuntime::from_json(&wrong_schema).is_err());
}

#[test]
fn erosion_rejects_unbounded_strength() {
    assert!(ErosionSettings::new(16, 16, 4, 1.0e39, 1.0e39).is_err(),
        "extreme strength/capacity must be rejected before an atomic step can fail");
}

#[test]
fn emitter_restore_requires_complete_state() {
    let settings = EmitterSettings::new(EmitterShape::Circle, 7, 2.0, 4.0, 4.0, 64).unwrap();
    let mut runtime = EmitterRuntime::new(settings).unwrap();
    runtime.emit(3).unwrap();

    let mut truncated = runtime.to_json();
    truncated.as_object_mut().unwrap().remove("state");
    assert!(EmitterRuntime::from_json(&truncated).is_err(),
        "a missing LCG state must be rejected");
    assert!(EmitterSettings::new(EmitterShape::Circle, 7, 2.0, 4.0, 4.0, usize::MAX).is_err(),
        "an unbounded particle cap must be rejected");
}

#[test]
fn speed_restore_requires_max_keys() {
    let settings = SpeedSettings::new(0.25, 4.0, 32).unwrap();
    let mut truncated = settings.to_json();
    truncated.as_object_mut().unwrap().remove("max_keys");
    assert!(SpeedSettings::from_json(&truncated).is_err(),
        "a missing capacity must be rejected, not silently defaulted");
}
