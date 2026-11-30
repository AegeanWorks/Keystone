//! Deterministic CPU-only cover-point selection contracts.

use keystone as k;
use k::cover_system::{CoverPoint, CoverRuntime, CoverSettings};

fn settings() -> CoverSettings {
    CoverSettings::new(16, 0.25).unwrap()
}

fn point(id: u64, x: f64, y: f64, z: f64, quality: f64) -> CoverPoint {
    CoverPoint { id, x, y, z, quality }
}

#[test]
fn settings_round_trip_and_validation() {
    let s = settings();
    assert_eq!(CoverSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["max_points"], 16);
    assert_eq!(s.report()["min_quality"], 0.25);
    assert!(CoverSettings::new(0, 0.25).is_err());
    assert!(CoverSettings::new(16, -0.1).is_err());
    assert!(CoverSettings::new(16, 1.1).is_err());
    assert!(CoverSettings::new(16, f64::NAN).is_err());
}

#[test]
fn two_runtimes_add_select_step_identically() {
    let mut first = CoverRuntime::new(settings()).unwrap();
    let mut replay = CoverRuntime::new(first.settings().clone()).unwrap();
    let points = [
        point(1, 0.0, 0.0, -1.0, 0.9),
        point(2, 0.0, 0.0, 1.0, 0.8),
        point(3, 2.0, 1.0, -2.0, 0.7),
        point(4, 0.0, 0.0, -0.5, 0.1),
    ];
    for p in points {
        first.add(p.clone()).unwrap();
        replay.add(p).unwrap();
    }
    assert_eq!(first.select(1.0, 2.0, 3.0, 0.5).unwrap(),
        replay.select(1.0, 2.0, 3.0, 0.5).unwrap());
    for _ in 0..3 {
        assert_eq!(first.step(0.25).unwrap(), replay.step(0.25).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_cover_system() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.cover_report()["max_points"], 16);
}

#[test]
fn selection_quality_distance_and_json_replay() {
    let mut first = CoverRuntime::new(settings()).unwrap();
    first.add(point(1, 0.0, 0.0, -1.0, 0.9)).unwrap();
    first.add(point(2, 0.0, 0.0, 1.0, 0.8)).unwrap();
    first.add(point(3, 3.0, 0.0, -3.0, 1.0)).unwrap();
    first.add(point(4, 0.0, 0.0, -0.5, 0.1)).unwrap();
    assert_eq!(first.select(0.0, 0.0, 0.0, 0.0).unwrap(), Some(1));
    assert_eq!(first.select(3.0, 0.0, -3.0, 0.0).unwrap(), Some(3));

    let mut replay = CoverRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(first.select(0.0, 0.0, 0.0, 0.0).unwrap(),
        replay.select(0.0, 0.0, 0.0, 0.0).unwrap());
    for _ in 0..3 {
        assert_eq!(first.step(0.1).unwrap(), replay.step(0.1).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());

    let snapshot = first.to_json();
    let duplicate = serde_json::json!({
        "schema": 1,
        "settings": settings().to_json(),
        "points": [point(1, 0.0, 0.0, -1.0, 0.9).to_json(),
                   point(1, 0.0, 0.0, -2.0, 0.9).to_json()],
        "selected": null,
        "tick": 0,
    });
    assert!(CoverRuntime::from_json(&duplicate).is_err());
    let mut unknown = snapshot.clone();
    unknown["selected"] = serde_json::json!(99);
    assert!(CoverRuntime::from_json(&unknown).is_err());
    let mut bad_schema = snapshot.clone();
    bad_schema["schema"] = serde_json::json!(2);
    assert!(CoverRuntime::from_json(&bad_schema).is_err());
    let mut missing = snapshot.clone();
    missing.as_object_mut().unwrap().remove("tick");
    assert!(CoverRuntime::from_json(&missing).is_err());
    assert!(first.add(point(5, 0.0, 0.0, -0.25, 0.95)).is_ok());
    assert!(first.step(0.0).is_err());
    assert!(first.select(f64::INFINITY, 0.0, 0.0, 0.0).is_err());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "cover-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("cover-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "cover-game".to_string() }
}
