//! Deterministic crafting station queue parity contracts (CPU-only).
//!
//! Mirrors the `crafting` parity suite: settings round-trip, replay equality,
//! engine exposure and FIFO completion with a bounded output buffer.

use keystone as k;
use k::crafting_station::{StationRuntime, StationSettings};

fn settings() -> StationSettings {
    StationSettings::new(16, 2.0, 64).unwrap()
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    assert_eq!(configured.report()["max_jobs"], 16);
    assert_eq!(configured.report()["speed"], 2.0);
    assert_eq!(StationSettings::from_json(&configured.to_json()).unwrap(), configured);
    assert!(StationSettings::new(16, 0.0, 64).is_err());
    assert!(StationSettings::new(16, f64::NAN, 64).is_err());
}

#[test]
fn stations_replay() {
    let mut first = StationRuntime::new(settings());
    let mut second = StationRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.enqueue("iron".to_string(), 1.0, "ingot".to_string(), 2).unwrap();
        runtime.enqueue("wood".to_string(), 0.5, "plank".to_string(), 4).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(0.25).unwrap(), second.step(0.25).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_crafting_station() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.station_report()["max_jobs"], 16);
}

#[test]
fn fifo_completion_and_bounded_outputs() {
    let mut runtime = StationRuntime::new(StationSettings::new(8, 1.0, 2).unwrap());
    runtime.enqueue("first".to_string(), 0.5, "a".to_string(), 1).unwrap();
    runtime.enqueue("second".to_string(), 1.0, "b".to_string(), 2).unwrap();
    runtime.enqueue("third".to_string(), 1.0, "c".to_string(), 3).unwrap();

    runtime.step(0.5).unwrap();
    assert_eq!(runtime.outputs(), &[("a".to_string(), 1)]);
    assert_eq!(runtime.jobs().len(), 2);
    runtime.step(0.5).unwrap();
    assert_eq!(runtime.outputs(), &[("b".to_string(), 2), ("c".to_string(), 3)]);
    runtime.step(0.5).unwrap();
    assert_eq!(runtime.outputs(), &[("b".to_string(), 2), ("c".to_string(), 3)]);
    assert!(runtime.jobs().is_empty());
    assert_eq!(runtime.report()["tick"], 3);

    let replay = StationRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.jobs(), runtime.jobs());
    assert_eq!(replay.outputs(), runtime.outputs());
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "station-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("station-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "station-game".to_string() }
}
