//! Deterministic CPU-only 2D fog-of-war contracts.

use keystone as k;
use k::fog_of_war::{FogRuntime, FogSettings};

fn settings() -> FogSettings {
    FogSettings::new(64, 48, 8.0, 0.25, 0.3).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(FogSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["width"], 64);
    assert_eq!(s.report()["height"], 48);
    assert_eq!(s.report()["reveal_radius"], 8.0);
    assert!(FogSettings::new(0, 48, 8.0, 0.25, 0.3).is_err());
    assert!(FogSettings::new(64, 48, -1.0, 0.25, 0.3).is_err());
    assert!(FogSettings::new(64, 48, 8.0, 1.5, 0.3).is_err());
    assert!(FogSettings::new(64, 48, 8.0, 0.25, -0.1).is_err());
}

#[test]
fn reveal_and_step_replay() {
    let mut first = FogRuntime::new(settings()).unwrap();
    let mut replay = FogRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        first.reveal(32.0, 24.0).unwrap();
        replay.reveal(32.0, 24.0).unwrap();
        assert_eq!(first.step(0.25).unwrap(), replay.step(0.25).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.report()["texels"], 64 * 48);
    assert_eq!(first.report()["schema"], 1);
    assert!(first.report()["visible"].as_u64().unwrap() > 0);
    assert!(first.reveal(f64::NAN, 24.0).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_fog_of_war() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.fog_of_war_report()["width"], 64);
}

#[test]
fn reveal_is_local_and_fade_is_monotone() {
    let mut runtime = FogRuntime::new(settings()).unwrap();
    runtime.reveal(32.0, 24.0).unwrap();
    let center = 24 * 64 + 32;
    assert!(runtime.visibility()[center] > 0.0);
    assert!(runtime.explored()[center] > 0.0);
    assert_eq!(runtime.visibility()[0], 0.0);
    assert_eq!(runtime.explored()[0], 0.0);

    let mut replay = FogRuntime::from_json(&runtime.to_json()).unwrap();
    let explored_before = runtime.report()["explored"].as_u64().unwrap();
    let mut last_visible = runtime.report()["visible"].as_u64().unwrap();
    for _ in 0..5 {
        let report = runtime.step(0.5).unwrap();
        assert_eq!(report, replay.step(0.5).unwrap());
        let visible = report["visible"].as_u64().unwrap();
        assert!(visible <= last_visible, "visibility must never increase while fading");
        last_visible = visible;
    }
    assert_eq!(runtime.to_json(), replay.to_json());
    assert!(runtime.report()["explored"].as_u64().unwrap() >= explored_before);
    assert!(runtime.visibility()[center] >= 0.0);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "fog-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("fog-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "fog-game".to_string() }
}
