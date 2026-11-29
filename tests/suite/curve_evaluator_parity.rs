//! Deterministic animation-style curve evaluator parity contracts.

use keystone as k;
use k::curve_evaluator::{CurveInterpolation, CurveKey, CurveRuntime, CurveSettings};

fn settings() -> CurveSettings {
    CurveSettings::new("speed", 16, true).unwrap()
}

fn key(time: f64, value: f64, interp: CurveInterpolation) -> CurveKey {
    CurveKey { time, value, interp }
}

#[test]
fn settings_round_trip() {
    let config = settings();
    assert_eq!(CurveSettings::from_json(&config.to_json()).unwrap(), config);
    assert_eq!(config.report()["curve_id"], "speed");
    assert_eq!(config.report()["max_keys"], 16);
    assert!(CurveSettings::new("", 16, true).is_err());
    assert!(CurveSettings::new("speed", 0, true).is_err());
}

#[test]
fn curve_replays() {
    let mut first = CurveRuntime::new(settings()).unwrap();
    let mut replay = CurveRuntime::new(settings()).unwrap();
    assert!(first.keys().is_empty());
    assert!(replay.keys().is_empty());
    for point in [
        key(0.0, 0.0, CurveInterpolation::Linear),
        key(1.0, 4.0, CurveInterpolation::Step),
        key(2.0, 8.0, CurveInterpolation::Cubic),
        key(3.0, 10.0, CurveInterpolation::Linear),
    ] {
        first.add_key(point).unwrap();
        replay.add_key(point).unwrap();
    }
    assert_eq!(first.keys().len(), 4);
    for sample in 0..=12 {
        let time = sample as f64 / 4.0 - 0.5;
        let expected = first.evaluate(time).unwrap();
        assert!(expected.is_finite());
        assert_eq!(replay.evaluate(time).unwrap(), expected);
    }
    assert_eq!(first.evaluate(-1.0).unwrap(), 0.0);
    assert_eq!(first.evaluate(9.0).unwrap(), 10.0);

    let kinds = [
        CurveInterpolation::Linear,
        CurveInterpolation::Step,
        CurveInterpolation::Cubic,
    ];
    let values: Vec<f64> = kinds.iter().map(|interp| {
        let mut runtime = CurveRuntime::new(settings()).unwrap();
        runtime.add_key(key(0.0, 0.0, *interp)).unwrap();
        runtime.add_key(key(2.0, 2.0, *interp)).unwrap();
        runtime.evaluate(0.5).unwrap()
    }).collect();
    assert_eq!(values[0], 0.5);
    assert_eq!(values[1], 0.0);
    assert!(values[2] > 0.0 && values[2] < values[0]);
    assert_ne!(values[0], values[1]);
    assert_ne!(values[1], values[2]);

    let replayed = CurveRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replayed.settings(), first.settings());
    assert_eq!(replayed.keys(), first.keys());
    for sample in 0..=12 {
        let time = sample as f64 / 4.0 - 0.5;
        assert_eq!(replayed.evaluate(time).unwrap(), first.evaluate(time).unwrap());
    }
    assert!(first.add_key(key(1.0, 99.0, CurveInterpolation::Linear)).is_err());
    assert!(first.evaluate(f64::NAN).is_err());
}

#[test]
fn step_is_deterministic() {
    let mut first = CurveRuntime::new(settings()).unwrap();
    let mut replay = CurveRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.to_json()["tick"], 3);
    assert_eq!(first.to_json(), replay.to_json());
    assert!(first.step(0.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_curve_evaluator() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.curve_report()["curve_id"], "speed");
}


#[test]
fn key_rejects_extreme_time() {
    let mut runtime = CurveRuntime::new(settings()).unwrap();
    assert!(runtime.add_key(key(1e200, 1.0, CurveInterpolation::Linear)).is_err());
}
#[test]
fn midrun_restore_continues_identically() {
    let mut first = CurveRuntime::new(settings()).unwrap();
    first.add_key(key(0.0, 0.0, CurveInterpolation::Linear)).unwrap();
    first.add_key(key(2.0, 2.0, CurveInterpolation::Cubic)).unwrap();
    first.step(1.0 / 60.0).unwrap();
    let mut replay = CurveRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.to_json(), replay.to_json());
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "curve-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("curve-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "curve-game".to_string() }
}
