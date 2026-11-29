//! Volumetric fog runtime contracts.

use keystone as k;
use k::volumetric_fog::{FogRuntime, FogSettings};
use k::math3d::Vec3;

fn settings(density: f64) -> FogSettings {
    FogSettings::new(64, 48, density, 0.4, 0.15, 8, Vec3::new(0.5, 0.6, 0.7)).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings(0.5);
    assert_eq!(FogSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["steps"], 8);
    assert!(FogSettings::new(0, 48, 0.5, 0.4, 0.15, 8, Vec3::ONE).is_err());
    assert!(FogSettings::new(64, 48, -0.1, 0.4, 0.15, 8, Vec3::ONE).is_err());
}

#[test]
fn density_integration_replays() {
    let mut first = FogRuntime::new(settings(0.5)).unwrap();
    let mut replay = FogRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.integral().len(), 64 * 48);
    assert!(first.integral().iter().all(|value| value.is_finite() && *value >= 0.0));
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_fog_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.fog_report()["steps"], 8);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_fog_density_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut thin = FogRuntime::new(settings(0.05)).unwrap();
    let mut thick = FogRuntime::new(settings(1.5)).unwrap();
    thin.step(1.0 / 60.0).unwrap();
    thick.step(1.0 / 60.0).unwrap();
    let pixels = device.render_volumetric_fog(&thin, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_volumetric_fog(&thin, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let different = device.render_volumetric_fog(&thick, 64, 48).unwrap();
    assert_ne!(pixels, different, "fog density must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "fog-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("fog-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "fog-game".to_string() }
}
