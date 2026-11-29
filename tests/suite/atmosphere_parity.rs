//! Deterministic analytic atmosphere contracts.

use keystone as k;
use k::atmosphere::{AtmosphereRuntime, AtmosphereSettings};

fn settings() -> AtmosphereSettings { AtmosphereSettings::new(64, 48, 0.5, 2.0, 0.3).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(AtmosphereSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["turbidity"], 2.0);
    assert!(AtmosphereSettings::new(0, 48, 0.5, 2.0, 0.3).is_err());
    assert!(AtmosphereSettings::new(64, 48, 0.5, -1.0, 0.3).is_err());
}

#[test]
fn sky_field_replays() {
    let mut first = AtmosphereRuntime::new(settings()).unwrap();
    let mut replay = AtmosphereRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.3).unwrap(), replay.step(0.3).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.luminance().len(), 64 * 48);
    assert!(first.luminance().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_atmosphere() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.atmosphere_report()["turbidity"], 2.0);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_atmosphere_sun_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut low = AtmosphereRuntime::new(settings()).unwrap();
    let mut high = AtmosphereRuntime::new(settings()).unwrap();
    low.step(0.05).unwrap();
    high.step(1.2).unwrap();
    let pixels = device.render_atmosphere(&low, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_atmosphere(&low, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_atmosphere(&high, 64, 48).unwrap();
    assert_ne!(pixels, different, "sun elevation must change sky pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "sky-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("sky-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "sky-game".to_string() }
}
