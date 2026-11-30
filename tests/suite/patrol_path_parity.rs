//! Deterministic CPU patrol-path parity contracts.

use keystone as k;
use k::patrol_path::{PatrolPoint, PatrolRuntime, PatrolSettings};

fn settings() -> PatrolSettings {
    PatrolSettings::new(16, 8, 1.0).unwrap()
}

fn square() -> Vec<PatrolPoint> {
    vec![
        PatrolPoint { x: 0.0, y: 0.0, z: 0.0, wait: 0.0 },
        PatrolPoint { x: 1.0, y: 0.0, z: 0.0, wait: 0.0 },
        PatrolPoint { x: 1.0, y: 0.0, z: 1.0, wait: 0.0 },
        PatrolPoint { x: 0.0, y: 0.0, z: 1.0, wait: 0.0 },
    ]
}

#[test]
fn settings_round_trip() {
    let config = settings();
    assert_eq!(config.report()["max_paths"], 16);
    assert_eq!(config.report()["speed"], 1.0);
    let restored = PatrolSettings::from_json(&config.to_json()).unwrap();
    assert_eq!(restored, config);
    assert_eq!(restored.to_json(), config.to_json());
    assert!(PatrolSettings::new(16, 8, 0.0).is_err());
}

#[test]
fn two_runtimes_replay_identically() {
    let mut first = PatrolRuntime::new(settings());
    let mut second = PatrolRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.add_path(1, square()).unwrap();
        runtime.start(1).unwrap();
        for _ in 0..3 {
            let report = runtime.step(0.25).unwrap();
            assert_eq!(report["active"], 1);
            assert_eq!(report["paths"], 1);
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.to_json(), second.to_json());
    let replay = PatrolRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replay.to_json(), first.to_json());
}

#[test]
fn engine_exposes_patrol_path() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.patrol_report()["max_paths"], 16);
}

#[test]
fn wrap_and_wait_replay_stably() {
    let mut runtime = PatrolRuntime::new(settings());
    runtime.add_path(9, vec![
        PatrolPoint { x: 0.0, y: 0.0, z: 0.0, wait: 1.0 },
        PatrolPoint { x: 1.0, y: 0.0, z: 0.0, wait: 0.5 },
    ]).unwrap();
    runtime.start(9).unwrap();
    assert_eq!(runtime.states()[&9].index, 0);
    assert_eq!(runtime.states()[&9].waiting, 1.0);

    // A wait consumes a whole step before any movement happens.
    runtime.step(0.25).unwrap();
    assert_eq!(runtime.states()[&9].waiting, 0.75);
    assert_eq!(runtime.states()[&9].x, 0.0);
    runtime.step(0.75).unwrap();
    assert_eq!(runtime.states()[&9].waiting, 0.0);

    // One unit at speed 1.0 arrives, then the loop wraps back to point 0.
    runtime.step(1.0).unwrap();
    let arrived = runtime.states()[&9].clone();
    assert_eq!(arrived.index, 1);
    assert_eq!(arrived.waiting, 0.5);
    assert_eq!(arrived.x, 1.0);
    runtime.step(0.5).unwrap();
    runtime.step(1.0).unwrap();
    let wrapped = runtime.states()[&9].clone();
    assert_eq!(wrapped.index, 0);
    assert_eq!(wrapped.waiting, 1.0);
    assert_eq!(wrapped.x, 0.0);

    let mut replay = PatrolRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    for _ in 0..3 {
        assert_eq!(replay.step(0.25).unwrap(), runtime.step(0.25).unwrap());
    }
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "patrol-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("patrol-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "patrol-game".to_string() }
}
