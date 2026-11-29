//! Screen-space refraction runtime contracts.

use keystone as k;
use k::screen_space_refraction::{RefractionRuntime, RefractionSettings};

fn settings(ior: f64) -> RefractionSettings {
    RefractionSettings::new(64, 48, 16, ior, 0.5, 0.1).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = RefractionSettings::new(64, 48, 16, 1.33, 0.5, 0.1).unwrap();
    assert_eq!(RefractionSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["ior"], 1.33);
    assert!(RefractionSettings::new(64, 48, 16, 1.0, 0.5, 0.1).is_err());
    assert!(RefractionSettings::new(64, 48, 16, 1.33, 0.0, 0.1).is_err());
}

#[test]
fn refraction_replays() {
    let mut first = RefractionRuntime::new(settings(1.33)).unwrap();
    let mut replay = RefractionRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), replay.step().unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.offsets().len(), 64 * 48);
    assert!(first.offsets().iter().all(|(dx, dy)|
        dx.is_finite() && dy.is_finite() && dx.abs() <= 1.0 && dy.abs() <= 1.0));
    assert!(first.tint().iter().all(|value|
        value.is_finite() && *value >= 0.0 && *value <= 1.0));
}

#[test]
fn engine_exposes_screen_space_refraction() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.refraction_report()["ior"], 1.33);
}

#[test]
fn ior_changes_offsets() {
    let mut low = RefractionRuntime::new(settings(1.1)).unwrap();
    let mut high = RefractionRuntime::new(settings(2.5)).unwrap();
    for _ in 0..3 {
        low.step().unwrap();
        high.step().unwrap();
    }
    assert_ne!(low.offsets(), high.offsets());
    assert_ne!(low.tint(), high.tint());
    let low_replay = RefractionRuntime::from_json(&low.to_json()).unwrap();
    let high_replay = RefractionRuntime::from_json(&high.to_json()).unwrap();
    assert_eq!(low_replay.offsets(), low.offsets());
    assert_eq!(low_replay.tint(), low.tint());
    assert_eq!(high_replay.offsets(), high.offsets());
    assert_eq!(high_replay.tint(), high.tint());
    for (dx, dy) in low.offsets().iter().chain(high.offsets().iter()) {
        assert!(dx.is_finite() && dy.is_finite());
    }
    for value in low.tint().iter().chain(high.tint().iter()) {
        assert!(value.is_finite() && *value >= 0.0 && *value <= 1.0);
    }
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "refraction-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("refraction-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "refraction-game".to_string() }
}
