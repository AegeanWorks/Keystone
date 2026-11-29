//! Deterministic light shaft contracts.

use keystone as k;
use k::light_shaft::{ShaftRuntime, ShaftSettings};

fn settings() -> ShaftSettings { ShaftSettings::new(64, 48, 0.9, 0.96).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(ShaftSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["density"], 0.9);
    assert!(ShaftSettings::new(0, 48, 0.9, 0.96).is_err());
    assert!(ShaftSettings::new(64, 48, -0.9, 0.96).is_err());
}

#[test]
fn shaft_field_replays() {
    let mut first = ShaftRuntime::new(settings()).unwrap();
    let mut replay = ShaftRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.2, 0.8).unwrap(), replay.step(0.2, 0.8).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 4);
    assert_eq!(first.shafts().len(), 64 * 48);
    assert!(first.shafts().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN, 0.8).is_err());
    let shifted = ShaftRuntime::new(ShaftSettings::new(64, 48, 0.9, 0.8).unwrap()).unwrap();
    assert_ne!(first.shafts(), shifted.shafts());
}

#[test]
fn engine_exposes_light_shaft() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.shaft_report()["density"], 0.9);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_shaft_density_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = ShaftRuntime::new(settings()).unwrap();
    let b = ShaftRuntime::new(ShaftSettings::new(64, 48, 1.8, 0.96).unwrap()).unwrap();
    let pixels = device.render_light_shaft(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_light_shaft(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_light_shaft(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "shaft density must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "shaft-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("shaft-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "shaft-game".to_string() }
}
