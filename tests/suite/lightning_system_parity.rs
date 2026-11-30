//! Deterministic lightning strike scheduler parity contracts (CPU-only).

use keystone as k;
use k::lightning_system::{LightningRuntime, LightningSettings};

fn settings() -> LightningSettings {
    LightningSettings::new(32, 7, 2).unwrap()
}

#[test]
fn settings_round_trip() {
    let s = settings();
    assert_eq!(s.report()["max_strikes"], 32);
    assert_eq!(s.report()["interval"], 2);
    assert_eq!(LightningSettings::from_json(&s.to_json()).unwrap(), s);
    assert!(LightningSettings::new(32, 7, 0).is_err());
    assert!(LightningSettings::new(0, 7, 2).is_err());
}

#[test]
fn two_runtimes_replay() {
    let mut first = LightningRuntime::new(settings());
    let mut second = LightningRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_lightning_system() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.lightning_report()["max_strikes"], 32);
}

#[test]
fn strikes_fire_on_interval_with_json_replay() {
    let mut runtime = LightningRuntime::new(LightningSettings::new(8, 11, 2).unwrap());
    for _ in 0..6 {
        runtime.step(0.25).unwrap();
    }
    assert_eq!(runtime.strikes().len(), 3);
    assert_eq!(runtime.strikes()[0].tick, 2);
    assert_eq!(runtime.strikes()[2].tick, 6);
    assert_eq!(runtime.next_id(), 4);
    let mut replay = LightningRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.strikes(), runtime.strikes());
    assert_eq!(replay.to_json(), runtime.to_json());
    for _ in 0..4 {
        assert_eq!(replay.step(0.5).unwrap(), runtime.step(0.5).unwrap());
    }
    assert_eq!(replay.to_json(), runtime.to_json());
    assert!(runtime.step(f64::NAN).is_err());
    assert!(runtime.step(0.0).is_err());
    assert!(runtime.step(-1.0).is_err());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "lightning-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("lightning-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "lightning-game".to_string() }
}
