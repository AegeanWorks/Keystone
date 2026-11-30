//! Deterministic CPU-only terrain erosion contracts.

use keystone as k;
use k::terrain_erosion::{ErosionRuntime, ErosionSettings};

fn settings() -> ErosionSettings {
    ErosionSettings::new(16, 16, 4, 0.2, 0.05).unwrap()
}

#[test]
fn settings_round_trip() {
    let s = settings();
    assert_eq!(ErosionSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["width"], 16);
    assert_eq!(s.report()["height"], 16);
    assert_eq!(s.report()["iterations"], 4);
    assert!(ErosionSettings::new(1, 16, 4, 0.2, 0.05).is_err());
}

#[test]
fn step_is_deterministic() {
    let mut first = ErosionRuntime::new(settings()).unwrap();
    let mut replay = ErosionRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), replay.step().unwrap());
    }
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.report()["cells"], 16 * 16);
}

#[test]
fn engine_exposes_terrain_erosion() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.erosion_report()["width"], 16);
}

#[test]
fn heights_are_bounded_and_strength_matters() {
    let mut runtime = ErosionRuntime::new(settings()).unwrap();
    for _ in 0..3 { runtime.step().unwrap(); }
    assert!(runtime.heights().iter().all(|h| h.is_finite() && *h >= 0.0 && *h <= 1.0));
    let replay = ErosionRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());

    let weak = ErosionSettings::new(16, 16, 4, 0.05, 0.05).unwrap();
    let mut other = ErosionRuntime::new(weak).unwrap();
    for _ in 0..3 { other.step().unwrap(); }
    assert_ne!(runtime.heights(), other.heights());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "erosion-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("erosion-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "erosion-game".to_string() }
}
