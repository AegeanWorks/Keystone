//! Deterministic audio reverb zone contracts.

use keystone as k;
use k::audio_reverb::{ReverbRuntime, ReverbZone};
use k::math3d::Vec3;

fn zone(id: &str, decay: f64) -> ReverbZone {
    ReverbZone::new(id, Vec3::new(0.0, 0.0, 0.0), 8.0, decay, 0.01, 0.5).unwrap()
}

#[test]
fn zones_serialize_and_validate() {
    let z = zone("hall", 0.7);
    assert_eq!(ReverbZone::from_json(&z.to_json()).unwrap(), z);
    assert_eq!(z.report()["id"], "hall");
    assert!(ReverbZone::new("bad", Vec3::ZERO, 0.0, 0.7, 0.01, 0.5).is_err());
    assert!(ReverbRuntime::new(0, vec![z]).is_err());
}

#[test]
fn impulse_and_convolution_replay() {
    let mut first = ReverbRuntime::new(8000, vec![zone("hall", 0.7)]).unwrap();
    let mut replay = ReverbRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(first.impulse(), replay.impulse());
    let input = vec![0.5, -0.25, 0.75, 0.0, 0.2];
    assert_eq!(first.apply(&input).unwrap(), replay.apply(&input).unwrap());
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.impulse().iter().all(|v| v.is_finite()));
    assert!(first.step(0.0).is_err());
}

#[test]
fn zone_selection_uses_listener_position() {
    let runtime = ReverbRuntime::new(8000, vec![zone("hall", 0.7)]).unwrap();
    assert!(runtime.zone_gain(Vec3::ZERO) > 0.0);
    assert_eq!(runtime.zone_gain(Vec3::new(100.0, 0.0, 0.0)), 0.0);
}

#[test]
fn engine_exposes_reverb_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.reverb_report()["zones"], 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "reverb-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("reverb-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "reverb-game".to_string() }
}
