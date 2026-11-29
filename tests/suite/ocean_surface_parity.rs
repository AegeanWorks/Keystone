//! Deterministic ocean spectrum and rendering contracts.

use keystone as k;
use k::ocean_surface::{OceanRuntime, WaveSpectrumSettings};

fn settings(amplitude: f64) -> WaveSpectrumSettings {
    WaveSpectrumSettings::new(16, amplitude, 0.6, 7).unwrap()
}

#[test]
fn wave_settings_serialize_and_validate() {
    let s = settings(1.0);
    assert_eq!(WaveSpectrumSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["grid"], 16);
    assert!(WaveSpectrumSettings::new(0, 1.0, 0.6, 7).is_err());
    assert!(WaveSpectrumSettings::new(3, 1.0, 0.6, 7).is_err());
    assert!(WaveSpectrumSettings::new(16, -1.0, 0.6, 7).is_err());
}

#[test]
fn fft_heights_replay_deterministically() {
    let mut first = OceanRuntime::new(settings(1.0)).unwrap();
    let mut replay = OceanRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.heights().len(), 16 * 16);
    assert!(first.heights().iter().all(|height| height.is_finite()));
    assert!(first.height(0.3, 0.7).is_finite());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_ocean_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ocean_report()["grid"], 16);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_ocean_shading_is_deterministic_and_amplitude_dependent() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut calm = OceanRuntime::new(settings(0.5)).unwrap();
    let mut rough = OceanRuntime::new(settings(3.0)).unwrap();
    calm.step(1.0 / 60.0).unwrap();
    rough.step(1.0 / 60.0).unwrap();
    let pixels = device.render_ocean(&calm, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_ocean(&calm, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let different = device.render_ocean(&rough, 64, 48).unwrap();
    assert_ne!(pixels, different, "wave amplitude must change ocean pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ocean-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("ocean-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ocean-game".to_string() }
}

