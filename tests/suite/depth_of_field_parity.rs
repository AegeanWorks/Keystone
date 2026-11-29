//! Deterministic depth-of-field contracts.

use keystone as k;
use k::depth_of_field::{DofRuntime, DofSettings};

fn settings() -> DofSettings { DofSettings::new(64, 48, 0.4, 0.08, 1.5).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(DofSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["focus_distance"], 0.4);
    assert!(DofSettings::new(0, 48, 0.4, 0.08, 1.5).is_err());
    assert!(DofSettings::new(64, 48, f64::NAN, 0.08, 1.5).is_err());
}

#[test]
fn coc_field_replays() {
    let mut first = DofRuntime::new(settings()).unwrap();
    let mut replay = DofRuntime::from_json(&first.to_json()).unwrap();
    let depth: Vec<f32> = (0..64 * 48).map(|i| (i % 11) as f32 / 10.0).collect();
    for _ in 0..3 {
        assert_eq!(first.step(&depth).unwrap(), replay.step(&depth).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.coc().len(), 64 * 48);
    assert!(first.coc().iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(first.step(&[]).is_err());
}

#[test]
fn engine_exposes_dof_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.dof_report()["focus_distance"], 0.4);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_dof_focus_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut near = DofRuntime::new(settings()).unwrap();
    let mut far = DofRuntime::new(DofSettings::new(64, 48, 2.0, 0.08, 1.5).unwrap()).unwrap();
    let depth: Vec<f32> = (0..64 * 48).map(|i| (i % 11) as f32 / 10.0).collect();
    near.step(&depth).unwrap();
    far.step(&depth).unwrap();
    let pixels = device.render_depth_of_field(&near, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_depth_of_field(&near, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_depth_of_field(&far, 64, 48).unwrap();
    assert_ne!(pixels, different, "focus distance must change defocus pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "dof-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("dof-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "dof-game".to_string() }
}
