//! Deterministic light cookie contracts.

use keystone as k;
use k::light_cookie::{CookieRuntime, CookieSettings};

fn settings() -> CookieSettings { CookieSettings::new(64, 48, 2.0, 0.25).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(CookieSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["scale"], 2.0);
    assert!(CookieSettings::new(0, 48, 2.0, 0.25).is_err());
    assert!(CookieSettings::new(64, 48, 0.0, 0.25).is_err());
}

#[test]
fn cookie_field_replays() {
    let mut first = CookieRuntime::new(settings()).unwrap();
    let mut replay = CookieRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.5).unwrap(), replay.step(0.5).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 4);
    assert_eq!(first.attenuation().len(), 64 * 48);
    assert!(first.attenuation().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let rotated = CookieRuntime::new(CookieSettings::new(64, 48, 2.0, 1.5).unwrap()).unwrap();
    assert_ne!(first.attenuation(), rotated.attenuation());
}

#[test]
fn engine_exposes_light_cookie() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.cookie_report()["scale"], 2.0);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_cookie_rotation_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = CookieRuntime::new(settings()).unwrap();
    let b = CookieRuntime::new(CookieSettings::new(64, 48, 2.0, 1.5).unwrap()).unwrap();
    let pixels = device.render_light_cookie(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_light_cookie(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_light_cookie(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "cookie rotation must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "cookie-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("cookie-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "cookie-game".to_string() }
}
