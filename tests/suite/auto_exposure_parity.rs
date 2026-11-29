//! Deterministic auto-exposure contracts.

use keystone as k;
use k::auto_exposure::{AutoExposureRuntime, ExposureSettings};
use serde_json::{json, Value};

fn settings() -> ExposureSettings {
    ExposureSettings::new(64, 48, 64, -4.0, 4.0, 0.25).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(ExposureSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["bins"], 64);
    assert!(ExposureSettings::new(64, 48, 64, -4.0, 4.0, 1.5).is_err());
    assert!(ExposureSettings::new(64, 48, 4, -4.0, 4.0, 0.25).is_err());
}

#[test]
fn exposure_adapts_and_replays() {
    let mut first = AutoExposureRuntime::new(settings()).unwrap();
    let mut replay = AutoExposureRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.25).unwrap(), replay.step(0.25).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.luminance().len(), 64 * 48);
    assert_eq!(first.histogram().len(), 64);
    assert_eq!(first.histogram().iter().map(|v| *v as usize).sum::<usize>(), 64 * 48);
    assert!(first.exposure() > 0.0);
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_auto_exposure() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.auto_exposure_report()["bins"], 64);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_exposure_time_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut early = AutoExposureRuntime::new(settings()).unwrap();
    let mut late = AutoExposureRuntime::new(settings()).unwrap();
    early.step(0.1).unwrap();
    late.step(3.0).unwrap();
    let pixels = device.render_auto_exposure(&early, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_auto_exposure(&early, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_auto_exposure(&late, 64, 48).unwrap();
    assert_ne!(pixels, different, "exposure time must change pixels");
}


#[test]
fn exposure_is_finite_for_extreme_ev() {
    let mut runtime = AutoExposureRuntime::new(
        ExposureSettings::new(8, 8, 8, -2000.0, 2000.0, 0.25).unwrap()).unwrap();
    runtime.step(1.0).unwrap();
    assert!(runtime.exposure().is_finite());
}

#[test]
fn new_preallocates_fields() {
    let runtime = AutoExposureRuntime::new(
        ExposureSettings::new(64, 48, 64, -4.0, 4.0, 0.25).unwrap()).unwrap();
    assert_eq!(runtime.report()["texels"], 64 * 48);
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "exposure-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("exposure-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> Value { json!({}) }
    fn actions(&self) -> Value { json!({"axes": []}) }
    fn status(&self) -> String { "exposure-game".to_string() }
}
