//! Deterministic entity label registry parity contracts (CPU-only).

use keystone as k;
use k::entity_labels::{LabelRuntime, LabelSettings};

fn settings() -> LabelSettings {
    LabelSettings::new(64, 128).unwrap()
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    assert_eq!(
        LabelSettings::from_json(&configured.to_json()).unwrap(),
        configured);
    assert_eq!(configured.report()["max_entities"], 64);
    assert_eq!(configured.report()["max_labels"], 128);
    assert!(LabelSettings::new(0, 128).is_err());
    assert!(LabelSettings::new(64, 0).is_err());
}

#[test]
fn runtimes_replay_identically() {
    let mut first = LabelRuntime::new(settings());
    let mut second = LabelRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.set(7, "role".to_string(), "tank".to_string()).unwrap();
        runtime.set(2, "role".to_string(), "dps".to_string()).unwrap();
        runtime.set(7, "team".to_string(), "blue".to_string()).unwrap();
        runtime.set(4, "role".to_string(), "tank".to_string()).unwrap();
        runtime.set(2, "role".to_string(), "support".to_string()).unwrap();
        assert_eq!(runtime.query("role", "tank").unwrap(), vec![4, 7]);
        assert!(runtime.remove(4, "role").unwrap());
        assert!(!runtime.remove(99, "role").unwrap());
        for _ in 0..3 {
            runtime.step(1.0 / 60.0).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.to_json()["tick"], 3);
    assert_eq!(first.events().len(), second.events().len());
    let replayed = LabelRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replayed, first);
    assert_eq!(replayed.to_json(), first.to_json());
    assert_eq!(replayed.report(), first.report());
}

#[test]
fn engine_exposes_entity_labels() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.labels_report()["max_entities"], 64);
}

#[test]
fn query_ordering_is_stable_after_replay() {
    let mut runtime = LabelRuntime::new(settings());
    runtime.set(30, "zone".to_string(), "north".to_string()).unwrap();
    runtime.set(4, "zone".to_string(), "north".to_string()).unwrap();
    runtime.set(17, "zone".to_string(), "north".to_string()).unwrap();
    runtime.set(9, "zone".to_string(), "south".to_string()).unwrap();
    let expected = vec![4, 17, 30];
    assert_eq!(runtime.query("zone", "north").unwrap(), expected);
    assert_eq!(runtime.query("zone", "north").unwrap(), expected);
    let replayed = LabelRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replayed.query("zone", "north").unwrap(), expected);
    assert_eq!(replayed.to_json(), runtime.to_json());
    assert_eq!(replayed.report(), runtime.report());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "labels-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("labels-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "labels-game".to_string() }
}
