//! Deterministic audio dynamics (compressor/limiter) parity contracts.

use keystone as k;
use k::audio_dynamics::{DynamicsRuntime, DynamicsSettings};

fn settings() -> DynamicsSettings {
    DynamicsSettings::new(-18.0, 4.0, 6.0, 16, 128, 6.0, 0.0).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(DynamicsSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["threshold_db"], -18.0);
    assert_eq!(s.report()["ratio"], 4.0);
    assert_eq!(s.report()["knee_db"], 6.0);
    assert!(DynamicsSettings::new(-18.0, 0.5, 6.0, 16, 128, 6.0, 0.0).is_err());
    assert!(DynamicsSettings::new(-18.0, 4.0, 6.0, 16, 128, 6.0, 1.0).is_err());
}

#[test]
fn dynamics_replays() {
    let mut first = DynamicsRuntime::new(settings()).unwrap();
    let mut replay = DynamicsRuntime::new(settings()).unwrap();
    let input: Vec<f64> = (0..64).map(|i| (i as f64 / 64.0).sin() * 0.5).collect();
    for _ in 0..3 {
        let (a_out, a_red) = first.process(&input).unwrap();
        let (b_out, b_red) = replay.process(&input).unwrap();
        assert_eq!(a_out, b_out);
        assert_eq!(a_red, b_red);
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report()["tick"], 3);
    let (output, reductions) = first.process(&input).unwrap();
    assert!(output.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)));
    assert!(reductions.iter().all(|r| r.detector_db.is_finite()
        && r.gain_db.is_finite() && r.reduction_db.is_finite()));
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_audio_dynamics() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.audio_dynamics_report()["ratio"], 4.0);
}

#[test]
fn limiter_caps_peaks() {
    let mut runtime = DynamicsRuntime::new(
        DynamicsSettings::new(-18.0, 4.0, 0.0, 16, 128, 0.0, -6.0).unwrap(),
    ).unwrap();
    let (output, _) = runtime.process(&[2.0, -2.0, 0.0]).unwrap();
    let ceiling = 10f64.powf(-6.0 / 20.0);
    for value in output {
        assert!(value <= ceiling + 1e-9, "peak above ceiling: {}", value);
        assert!(value >= -ceiling - 1e-9, "peak below -ceiling: {}", value);
    }
    let mut pass = DynamicsRuntime::new(
        DynamicsSettings::new(-18.0, 1.0, 0.0, 16, 128, 0.0, 0.0).unwrap(),
    ).unwrap();
    let input = [0.5, -0.5, 0.25, 0.0];
    let (first, _) = pass.process(&input).unwrap();
    let (second, _) = pass.process(&input).unwrap();
    assert_eq!(first, input.to_vec());
    assert_eq!(first, second);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "dynamics-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("dynamics-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "dynamics-game".to_string() }
}
