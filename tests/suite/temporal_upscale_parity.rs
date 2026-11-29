//! Deterministic temporal upscaling contracts.

use keystone as k;
use k::temporal_upscale::{UpscaleRuntime, UpscaleSettings};

fn settings() -> UpscaleSettings {
    UpscaleSettings::new(32, 24, 64, 48, 0.2, 0.9, 1.0).unwrap()
}

fn frame() -> Vec<f32> {
    (0..32 * 24).map(|i| (i % 7) as f32 / 6.0).collect()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(UpscaleSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["scale"], 2.0);
    assert!(UpscaleSettings::new(64, 48, 32, 24, 0.2, 0.9, 1.0).is_err());
    assert!(UpscaleSettings::new(32, 24, 64, 48, 1.5, 0.9, 1.0).is_err());
}

#[test]
fn upscale_replays() {
    let frame = frame();
    let mut first = UpscaleRuntime::new(settings()).unwrap();
    let mut replay = UpscaleRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(&frame).unwrap(), replay.step(&frame).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.resolved().len(), 64 * 48);
    assert!(first.resolved().iter().all(|value| value.is_finite()));
    assert!(first.step(&[]).is_err());

    let mut soft = UpscaleRuntime::new(
        UpscaleSettings::new(32, 24, 64, 48, 0.0, 0.9, 1.0).unwrap(),
    )
    .unwrap();
    let mut sharp = UpscaleRuntime::new(
        UpscaleSettings::new(32, 24, 64, 48, 1.0, 0.9, 1.0).unwrap(),
    )
    .unwrap();
    soft.step(&frame).unwrap();
    sharp.step(&frame).unwrap();
    assert_ne!(soft.resolved(), sharp.resolved());
}

#[test]
fn engine_exposes_temporal_upscale() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.upscale_report()["scale"], 2.0);
}

#[test]
fn upscale_is_bounded_and_jitter_changes_output() {
    let frame = frame();
    let mut steady = UpscaleRuntime::new(
        UpscaleSettings::new(32, 24, 64, 48, 0.2, 0.9, 0.0).unwrap(),
    )
    .unwrap();
    let mut jittered = UpscaleRuntime::new(
        UpscaleSettings::new(32, 24, 64, 48, 0.2, 0.9, 2.0).unwrap(),
    )
    .unwrap();
    steady.step(&frame).unwrap();
    jittered.step(&frame).unwrap();
    assert!(jittered
        .resolved()
        .iter()
        .all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
    assert_ne!(steady.resolved(), jittered.resolved());

    let replay = UpscaleRuntime::from_json(&jittered.to_json()).unwrap();
    assert_eq!(replay.to_json(), jittered.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "upscale-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("upscale-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "upscale-game".to_string() }
}
