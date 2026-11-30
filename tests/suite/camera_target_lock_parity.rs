//! Deterministic camera target lock parity contracts (CPU-only).

use keystone as k;
use k::camera_target_lock::{LockRuntime, LockSettings, LockTarget};

#[test]
fn settings_round_trip() {
    let settings = LockSettings::new(16, 2.0, 50.0).unwrap();
    assert_eq!(settings.report()["max_targets"], 16);
    assert_eq!(settings.report()["max_distance"].as_f64(), Some(50.0));
    assert_eq!(LockSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(LockSettings::new(0, 2.0, 50.0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let settings = || LockSettings::new(16, 2.0, 50.0).unwrap();
    let mut first = LockRuntime::new(settings());
    let mut second = LockRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.add(LockTarget { id: 1, x: 0.0, y: 0.0, z: -10.0 }).unwrap();
        runtime.add(LockTarget { id: 2, x: 5.0, y: 0.0, z: 0.0 }).unwrap();
        assert_eq!(runtime.update([0.0, 0.0, 0.0], 0.0).unwrap(), Some(1));
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_camera_target_lock() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.lock_report()["max_targets"], 16);
    engine.tick(None).unwrap();
    assert_eq!(engine.lock_report()["max_targets"], 16);
}

#[test]
fn heading_selection_and_hysteresis_replay() {
    let settings = LockSettings::new(16, 2.0, 50.0).unwrap();
    let mut first = LockRuntime::new(settings);
    first.add(LockTarget { id: 1, x: 0.0, y: 0.0, z: -10.0 }).unwrap();
    first.add(LockTarget { id: 2, x: 10.0, y: 0.0, z: 0.0 }).unwrap();
    first.add(LockTarget { id: 3, x: 0.0, y: 0.0, z: 10.0 }).unwrap();

    let mut replay = LockRuntime::from_json(&first.to_json()).unwrap();
    let sequence = [
        ([0.0, 0.0, 0.0], 0.0, Some(1)),
        ([0.0, 0.0, 0.0], std::f64::consts::FRAC_PI_2, Some(1)),
        ([0.0, 0.0, 0.0], std::f64::consts::PI, Some(3)),
    ];
    for (camera, heading, expected) in sequence {
        assert_eq!(first.update(camera, heading).unwrap(), expected);
        assert_eq!(replay.update(camera, heading).unwrap(), expected);
        assert_eq!(first.report(), replay.report());
        assert_eq!(first.to_json(), replay.to_json());
        first.step(0.1).unwrap();
        replay.step(0.1).unwrap();
        assert_eq!(first.report(), replay.report());
        assert_eq!(first.to_json(), replay.to_json());
    }
    assert_eq!(first.to_json(), replay.to_json());
    first.clear().unwrap();
    assert_eq!(first.active(), None);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "target-lock-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("target-lock-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "target-lock-game".to_string() }
}
