//! Deterministic temporal anti-aliasing contracts.

use keystone as k;
use k::temporal_aa::{TaaRuntime, TaaSettings};

fn settings() -> TaaSettings { TaaSettings::new(64, 48, 0.9, 1.0, true).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(TaaSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["blend"], 0.9);
    assert!(TaaSettings::new(0, 48, 0.9, 1.0, true).is_err());
    assert!(TaaSettings::new(64, 48, 1.5, 1.0, true).is_err());
}

#[test]
fn history_replays_deterministically() {
    let mut first = TaaRuntime::new(settings()).unwrap();
    let mut replay = TaaRuntime::from_json(&first.to_json()).unwrap();
    let frame: Vec<f32> = (0..64 * 48).map(|i| (i % 17) as f32 / 16.0).collect();
    for _ in 0..3 {
        assert_eq!(first.step(&frame).unwrap(), replay.step(&frame).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.history().len(), 64 * 48);
    assert!(first.history().iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(first.step(&[]).is_err());
}

#[test]
fn engine_exposes_taa_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.taa_report()["blend"], 0.9);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_taa_history_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut runtime = TaaRuntime::new(settings()).unwrap();
    let mut other = TaaRuntime::new(settings()).unwrap();
    let frame_a: Vec<f32> = (0..64 * 48).map(|i| (i % 5) as f32 / 4.0).collect();
    let frame_b: Vec<f32> = (0..64 * 48).map(|i| (i % 13) as f32 / 12.0).collect();
    runtime.step(&frame_a).unwrap();
    other.step(&frame_b).unwrap();
    let pixels = device.render_temporal_aa(&runtime, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_temporal_aa(&runtime, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_temporal_aa(&other, 64, 48).unwrap();
    assert_ne!(pixels, different, "history must change TAA pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "taa-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("taa-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "taa-game".to_string() }
}
