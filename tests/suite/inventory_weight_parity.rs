//! Deterministic inventory weight parity: settings, replay, engine exposure and capacity.

use keystone as k;
use k::inventory_weight::{WeightRuntime, WeightSettings};

fn settings() -> WeightSettings {
    WeightSettings::new(16, 100.0).unwrap()
}

fn replay_runtime() -> WeightRuntime {
    let mut runtime = WeightRuntime::new(settings());
    runtime.add(1, "potion".to_string(), 1.5, 4).unwrap();
    runtime.add(2, "coin".to_string(), 0.1, 10).unwrap();
    runtime.remove(1, 1).unwrap();
    runtime
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    let replay = WeightSettings::from_json(&configured.to_json()).unwrap();
    assert_eq!(replay, configured);
    assert_eq!(replay.max_items, 16);
    assert_eq!(replay.capacity, 100.0);
    assert_eq!(configured.report()["max_items"], 16);
    assert_eq!(configured.report()["capacity"].as_f64(), Some(100.0));
    assert!(WeightSettings::new(0, 100.0).is_err());
    assert!(WeightSettings::new(16, 0.0).is_err());
    assert!(WeightSettings::new(16, f64::NAN).is_err());
}

#[test]
fn weight_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.items().len(), 2);
    assert!(first.total_weight() > 0.0);
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_inventory_weight() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.weight_report()["max_items"], 16);
}

#[test]
fn capacity_enforced_and_json_replay() {
    let mut runtime = WeightRuntime::new(WeightSettings::new(2, 10.0).unwrap());
    runtime.add(1, "anvil".to_string(), 6.0, 1).unwrap();
    let before = runtime.to_json();
    assert!(runtime.add(2, "overflow".to_string(), 5.0, 1).is_err());
    assert!(runtime.add(1, "duplicate".to_string(), 1.0, 1).is_err());
    assert!(runtime.add(2, "  ".to_string(), 1.0, 1).is_err());
    assert!(runtime.add(2, "bad".to_string(), f64::NAN, 1).is_err());
    assert!(runtime.add(2, "bad".to_string(), 1.0, 0).is_err());
    assert!(runtime.add(2, "huge".to_string(), f64::MAX, 2).is_err());
    assert_eq!(runtime.to_json(), before);

    runtime.add(2, "small".to_string(), 2.0, 1).unwrap();
    assert!(runtime.add(3, "third".to_string(), 0.5, 1).is_err());
    assert!(runtime.remove(2, 2).is_err());
    runtime.remove(2, 1).unwrap();
    assert_eq!(runtime.items().len(), 1);

    runtime.step(1.0 / 60.0).unwrap();
    let replay = WeightRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.items(), runtime.items());
    assert_eq!(replay.total_weight(), runtime.total_weight());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "weight-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("weight-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "weight-game".to_string() }
}
