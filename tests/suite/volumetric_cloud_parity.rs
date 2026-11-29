//! Deterministic volumetric cloud contracts.

use keystone as k;
use k::volumetric_cloud::{CloudRuntime, CloudSettings};

fn settings() -> CloudSettings { CloudSettings::new(64, 48, 0.6, 1.2).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(CloudSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["coverage"], 0.6);
    assert!(CloudSettings::new(0, 48, 0.6, 1.2).is_err());
    assert!(CloudSettings::new(64, 48, -0.6, 1.2).is_err());
}

#[test]
fn cloud_density_replays() {
    let mut first = CloudRuntime::new(settings()).unwrap();
    let mut replay = CloudRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.3).unwrap(), replay.step(0.3).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.density().len(), 64 * 48);
    assert!(first.density().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let dense = CloudRuntime::new(CloudSettings::new(64, 48, 0.6, 2.5).unwrap()).unwrap();
    assert_ne!(first.density(), dense.density());
}

#[test]
fn engine_exposes_volumetric_clouds() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.cloud_report()["coverage"], 0.6);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_cloud_density_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut thin = CloudRuntime::new(settings()).unwrap();
    let mut thick = CloudRuntime::new(CloudSettings::new(64, 48, 0.6, 2.5).unwrap()).unwrap();
    thin.step(0.3).unwrap();
    thick.step(0.3).unwrap();
    let pixels = device.render_volumetric_clouds(&thin, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_volumetric_clouds(&thin, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_volumetric_clouds(&thick, 64, 48).unwrap();
    assert_ne!(pixels, different, "cloud density must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "cloud-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("cloud-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "cloud-game".to_string() }
}
