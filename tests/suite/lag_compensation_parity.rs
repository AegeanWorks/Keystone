//! Deterministic lag compensation parity contracts.

use keystone as k;
use k::lag_compensation::{LagRuntime, LagSettings, Snapshot};

#[test]
fn settings_round_trip() {
    let settings = LagSettings::new(64, 32).unwrap();
    assert_eq!(settings.report()["max_snapshots"], 64);
    assert_eq!(settings.report()["max_rewind"], 32);
    assert_eq!(LagSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(LagSettings::new(0, 1).is_err());
    assert!(LagSettings::new(1, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = LagRuntime::new(LagSettings::new(64, 32).unwrap());
    let mut second = LagRuntime::new(LagSettings::new(64, 32).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.record(1, 1.0, 2.0, 3.0).unwrap();
        runtime.step(0.5).unwrap();
        runtime.record(2, 4.0, 5.0, 6.0).unwrap();
        runtime.step(0.5).unwrap();
        runtime.record(3, 7.0, 8.0, 9.0).unwrap();
        runtime.step(0.5).unwrap();
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_lag_compensation() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.lag_report()["max_snapshots"], 64);
    engine.tick(None).unwrap();
    assert_eq!(engine.lag_report()["max_snapshots"], 64);
}

#[test]
fn rewind_returns_expected_snapshot_and_replays() {
    let mut runtime = LagRuntime::new(LagSettings::new(4, 3).unwrap());
    assert!(runtime.record(99, f64::NAN, 0.0, 0.0).is_err());
    assert!(runtime.step(0.0).is_err());
    runtime.record(10, 1.0, 2.0, 3.0).unwrap();
    runtime.step(0.5).unwrap();
    runtime.record(20, 4.0, 5.0, 6.0).unwrap();
    runtime.step(0.5).unwrap();

    let expected = Snapshot { tick: 1, id: 20, x: 4.0, y: 5.0, z: 6.0 };
    assert_eq!(runtime.rewind(1).unwrap(), Some(expected));
    let replay = LagRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.history(), runtime.history());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.rewind(1).unwrap(), runtime.rewind(1).unwrap());

    let mut capped = LagRuntime::new(LagSettings::new(2, 3).unwrap());
    capped.record(1, 0.0, 0.0, 0.0).unwrap();
    capped.step(0.5).unwrap();
    capped.record(2, 1.0, 1.0, 1.0).unwrap();
    capped.step(0.5).unwrap();
    capped.record(3, 2.0, 2.0, 2.0).unwrap();
    capped.step(0.5).unwrap();
    assert_eq!(capped.history().len(), 2);
    assert_eq!(capped.history()[0].tick, 1);
    assert_eq!(capped.history()[1].tick, 2);
    assert_eq!(capped.rewind(2).unwrap().map(|snapshot| snapshot.tick), Some(1));
    assert!(capped.rewind(3).unwrap().is_none());
    assert!(capped.rewind(4).is_err());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "lag-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("lag-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "lag-game".to_string() }
}
