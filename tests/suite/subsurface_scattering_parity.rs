//! Deterministic subsurface scattering contracts.

use keystone as k;
use k::subsurface_scattering::{SssSettings, SubsurfaceRuntime};

fn settings(strength: f64) -> SssSettings {
    SssSettings::new(64, 48, 0.3, 8, [1.0, 0.4, 0.25], strength).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings(0.9);
    assert_eq!(SssSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["radius"], 0.3);
    assert!(SssSettings::new(64, 48, 0.3, 2, [1.0, 0.4, 0.25], 0.9).is_err());
    assert!(SssSettings::new(64, 48, 0.3, 8, [1.0, -0.4, 0.25], 0.9).is_err());
}

#[test]
fn sss_field_replays() {
    let mut first = SubsurfaceRuntime::new(settings(0.9)).unwrap();
    let mut replay = SubsurfaceRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.2).unwrap(), replay.step(0.2).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.diffusion(), replay.diffusion());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.diffusion().len(), 64 * 48);
    assert!(first.diffusion().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let mut strong = SubsurfaceRuntime::new(settings(1.8)).unwrap();
    strong.step(0.2).unwrap();
    assert_ne!(first.diffusion(), strong.diffusion(), "SSS strength must change diffusion");
}

#[test]
fn engine_exposes_subsurface_scattering() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.sss_report()["radius"], 0.3);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_sss_strength_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut weak = SubsurfaceRuntime::new(settings(0.9)).unwrap();
    let mut strong = SubsurfaceRuntime::new(settings(1.8)).unwrap();
    weak.step(0.2).unwrap();
    strong.step(0.2).unwrap();
    let pixels = device.render_subsurface_scattering(&weak, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_subsurface_scattering(&weak, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_subsurface_scattering(&strong, 64, 48).unwrap();
    assert_ne!(pixels, different, "SSS strength must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "sss-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("sss-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "sss-game".to_string() }
}
