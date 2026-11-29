//! Deterministic sidechain ducking parity contracts.

use keystone as k;
use k::audio_ducking::{DuckRuntime, DuckSettings};

fn settings() -> DuckSettings {
    DuckSettings::new(-12.0, -6.0, 16, 128, 8).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(DuckSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["threshold_db"], -12.0);
    assert_eq!(s.report()["reduction_db"], -6.0);
    assert_eq!(s.report()["attack_frames"], 16);
    assert!(DuckSettings::new(-12.0, 1.0, 16, 128, 8).is_err());
    assert!(DuckSettings::new(-12.0, -61.0, 16, 128, 8).is_err());
    assert!(DuckSettings::new(f64::NAN, -6.0, 16, 128, 8).is_err());
    assert!(DuckSettings::new(-12.0, -6.0, 0, 128, 8).is_err());
}

#[test]
fn ducking_replays() {
    let mut first = DuckRuntime::new(settings()).unwrap();
    let mut replay = DuckRuntime::new(settings()).unwrap();
    let sequence: Vec<f64> = (0..24).map(|i| -18.0 + i as f64 * 2.0).collect();
    for _ in 0..3 {
        for &db in &sequence {
            assert_eq!(first.process(db).unwrap(), replay.process(db).unwrap());
        }
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["schema"], 1);
    assert_eq!(first.report()["tick"], 3);
    assert!(first.process(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_audio_ducking() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ducking_report()["threshold_db"], -12.0);
}

#[test]
fn loud_detector_ducks_and_quiet_recovers() {
    let mut runtime = DuckRuntime::new(settings()).unwrap();
    let first = runtime.process(0.0).unwrap();
    assert_eq!(first.detector_db, 0.0);
    assert!(first.ducking);

    for _ in 0..500 {
        runtime.process(0.0).unwrap();
    }
    let ducked = runtime.process(0.0).unwrap();
    assert!(ducked.gain_db < -5.0, "expected deep duck, got {}", ducked.gain_db);
    assert!(ducked.ducking);

    // A JSON replay taken at the ducked state continues identically.
    let mut replay = DuckRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.envelope_db(), runtime.envelope_db());
    let tail: Vec<f64> = std::iter::repeat(0.0).take(8)
        .chain(std::iter::repeat(-40.0).take(600))
        .collect();
    for &db in &tail {
        assert_eq!(replay.process(db).unwrap(), runtime.process(db).unwrap());
    }
    let quiet = runtime.process(-40.0).unwrap();
    assert!(!quiet.ducking);
    assert!(quiet.gain_db > -0.1, "expected recovery, got {}", quiet.gain_db);
    assert!(quiet.gain_db > ducked.gain_db);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ducking-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("ducking-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ducking-game".to_string() }
}
