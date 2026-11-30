//! Deterministic projectile ballistics parity contracts.

use keystone as k;
use k::projectile_ballistics::{BallisticRuntime, BallisticSettings};

#[test]
fn settings_round_trip() {
    let settings = BallisticSettings::new(32, -9.81, 0.01, 100.0).unwrap();
    assert_eq!(settings.report()["max_projectiles"], 32);
    assert_eq!(settings.report()["gravity"].as_f64(), Some(-9.81));
    assert_eq!(settings.report()["max_speed"].as_f64(), Some(100.0));
    assert_eq!(BallisticSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(BallisticSettings::new(0, -9.81, 0.01, 100.0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = BallisticRuntime::new(
        BallisticSettings::new(32, -9.81, 0.01, 100.0).unwrap(),
    );
    let mut second = BallisticRuntime::new(
        BallisticSettings::new(32, -9.81, 0.01, 100.0).unwrap(),
    );
    for runtime in [&mut first, &mut second] {
        runtime.spawn(0.0, 10.0, 0.0, 5.0, 0.0, 0.0).unwrap();
        runtime.spawn(1.0, 10.0, 0.0, 0.0, 2.0, 1.0).unwrap();
        for _ in 0..3 {
            runtime.step(0.1).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_projectile_ballistics() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ballistics_report()["max_projectiles"], 32);
    engine.tick(None).unwrap();
    assert_eq!(engine.ballistics_report()["max_projectiles"], 32);
}

#[test]
fn trajectories_descend_and_json_replay_equal() {
    let mut runtime = BallisticRuntime::new(
        BallisticSettings::new(32, -9.81, 0.01, 100.0).unwrap(),
    );
    let id = runtime.spawn(0.0, 10.0, 0.0, 5.0, 0.0, 0.0).unwrap();
    assert_eq!(id, 1);
    let start_y = runtime.projectiles()[0].y;
    for _ in 0..3 {
        runtime.step(0.1).unwrap();
    }
    assert!(runtime.projectiles()[0].y < start_y);

    let mut replay = BallisticRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.to_json(), runtime.to_json());
    for _ in 0..3 {
        assert_eq!(replay.step(0.1).unwrap(), runtime.step(0.1).unwrap());
    }
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ballistics-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("ballistics-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ballistics-game".to_string() }
}
