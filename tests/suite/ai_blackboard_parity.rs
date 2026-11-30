//! Deterministic AI blackboard parity contracts (CPU-only).

use keystone as k;
use k::ai_blackboard::{BlackboardRuntime, BlackboardSettings};

fn settings() -> BlackboardSettings {
    BlackboardSettings::new(32, 64).unwrap()
}

#[test]
fn settings_round_trip() {
    let settings = settings();
    assert_eq!(settings.report()["max_entries"], 32);
    assert_eq!(settings.report()["max_history"], 64);
    assert_eq!(BlackboardSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(BlackboardSettings::new(0, 64).is_err());
    assert!(BlackboardSettings::new(32, 0).is_err());
}

#[test]
fn two_runtimes_write_read_step_identically() {
    let mut first = BlackboardRuntime::new(settings());
    let mut second = BlackboardRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.write("target".to_string(), 4.0, 2).unwrap();
        runtime.write("alert".to_string(), 1.0, 5).unwrap();
        assert_eq!(runtime.read("target").unwrap(), Some(4.0));
        assert_eq!(runtime.read("missing").unwrap(), None);
        for _ in 0..3 {
            runtime.step(1.0 / 60.0).unwrap();
        }
        assert_eq!(runtime.report()["tick"], 3);
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(second.to_json()["tick"], 3);
}

#[test]
fn engine_exposes_ai_blackboard() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    let report = engine.blackboard_report();
    assert_eq!(report["max_entries"], 32);
    assert_eq!(report["tick"], 0);
    assert_eq!(report["schema"], 1);
}

#[test]
fn ttl_expiry_is_stable_and_json_replayable() {
    let mut first = BlackboardRuntime::new(settings());
    first.write("target".to_string(), 9.0, 1).unwrap();
    assert_eq!(first.read("target").unwrap(), Some(9.0));
    first.step(1.0).unwrap();
    assert_eq!(first.read("target").unwrap(), None);
    first.step(1.0).unwrap();
    assert!(first.values().is_empty());
    assert_eq!(first.report()["expired"], 1);

    let mut replay = BlackboardRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replay.report(), first.report());
    assert_eq!(replay.to_json(), first.to_json());
    assert_eq!(replay.step(1.0).unwrap(), first.step(1.0).unwrap());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "blackboard-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("blackboard-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "blackboard-game".to_string() }
}
