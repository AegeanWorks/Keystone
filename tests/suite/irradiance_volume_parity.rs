//! Deterministic irradiance volume contracts.

use keystone as k;
use k::irradiance_volume::{IrradianceRuntime, VolumeSettings};

fn settings() -> VolumeSettings { VolumeSettings::new(8, 8, 0.5, 1.0).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(VolumeSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["spacing"], 0.5);
    assert!(VolumeSettings::new(0, 8, 0.5, 1.0).is_err());
    assert!(VolumeSettings::new(8, 8, 0.0, 1.0).is_err());
}

#[test]
fn irradiance_grid_replays() {
    let mut first = IrradianceRuntime::new(settings()).unwrap();
    let mut replay = IrradianceRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.5).unwrap(), replay.step(0.5).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 4);
    assert_eq!(first.samples().len(), 8 * 8);
    assert!(first.samples().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let bright = IrradianceRuntime::new(VolumeSettings::new(8, 8, 0.5, 2.0).unwrap()).unwrap();
    assert_ne!(first.samples(), bright.samples());
}

#[test]
fn engine_exposes_irradiance_volume() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.irradiance_report()["spacing"], 0.5);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_irradiance_intensity_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = IrradianceRuntime::new(settings()).unwrap();
    let b = IrradianceRuntime::new(VolumeSettings::new(8, 8, 0.5, 2.0).unwrap()).unwrap();
    let pixels = device.render_irradiance_volume(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_irradiance_volume(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_irradiance_volume(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "irradiance intensity must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "irradiance-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("irradiance-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "irradiance-game".to_string() }
}
