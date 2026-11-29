//! Deterministic color grading contracts.

use keystone as k;
use k::color_grading::{GradingRuntime, GradingSettings};

fn settings() -> GradingSettings { GradingSettings::new(64, 0.05, 1.1, 0.9, 1.2).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(GradingSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["gamma"], 1.1);
    assert!(GradingSettings::new(0, 0.05, 1.1, 0.9, 1.2).is_err());
    assert!(GradingSettings::new(64, 0.05, 0.0, 0.9, 1.2).is_err());
}

#[test]
fn grading_lut_replays() {
    let mut first = GradingRuntime::new(settings()).unwrap();
    let mut replay = GradingRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.1).unwrap(), replay.step(0.1).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.lut().len(), 64 * 3);
    assert!(first.lut().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let other = GradingRuntime::new(GradingSettings::new(64, -0.1, 1.1, 0.9, 1.2).unwrap()).unwrap();
    assert_ne!(first.lut(), other.lut());
}

#[test]
fn engine_exposes_color_grading() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.grading_report()["gamma"], 1.1);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_grading_lift_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = GradingRuntime::new(settings()).unwrap();
    let b = GradingRuntime::new(GradingSettings::new(64, -0.1, 1.1, 0.9, 1.2).unwrap()).unwrap();
    let pixels = device.render_color_grading(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_color_grading(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_color_grading(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "grading lift must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "grading-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("grading-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "grading-game".to_string() }
}
