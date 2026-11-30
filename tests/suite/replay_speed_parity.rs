//! Deterministic replay playback speed parity contracts.

use keystone as k;
use k::replay_speed::{SpeedKey, SpeedRuntime, SpeedSettings};

#[test]
fn settings_round_trip() {
    let settings = SpeedSettings::new(0.25, 4.0, 32).unwrap();
    assert_eq!(settings.report()["min_speed"], 0.25);
    assert_eq!(settings.report()["max_speed"], 4.0);
    assert_eq!(SpeedSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(SpeedSettings::new(0.0, 4.0, 32).is_err());
    assert!(SpeedSettings::new(0.25, 4.0, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = SpeedRuntime::new(SpeedSettings::new(0.25, 4.0, 32).unwrap());
    let mut second = SpeedRuntime::new(SpeedSettings::new(0.25, 4.0, 32).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.set_key(0, 2.0).unwrap();
        runtime.step(0.5).unwrap();
        runtime.set_key(1, 0.5).unwrap();
        runtime.step(0.5).unwrap();
        runtime.step(0.5).unwrap();
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_replay_speed() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.replay_speed_report()["max_speed"], 4.0);
    engine.tick(None).unwrap();
    assert_eq!(engine.replay_speed_report()["max_speed"], 4.0);
}

#[test]
fn speed_keys_change_position_and_json_replay() {
    let mut runtime = SpeedRuntime::new(SpeedSettings::new(0.25, 4.0, 16).unwrap());
    runtime.set_key(1, 2.0).unwrap();
    runtime.set_key(0, 0.5).unwrap();
    assert_eq!(runtime.keys()[0], SpeedKey { tick: 0, speed: 0.5 });
    let before = runtime.step(1.0).unwrap();
    assert_eq!(before["speed"], 0.5);
    assert_eq!(runtime.position(), 0.5);
    let after = runtime.step(1.0).unwrap();
    assert_eq!(after["speed"], 2.0);
    assert_eq!(runtime.position(), 2.5);
    runtime.seek(10.0).unwrap();
    assert_eq!(runtime.position(), 10.0);
    let replay = SpeedRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.keys(), runtime.keys());
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "replay-speed-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("replay-speed-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "replay-speed-game".to_string() }
}
