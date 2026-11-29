//! Deterministic screen-space global illumination contracts.

use keystone as k;
use k::screen_space_gi::{GiSettings, ScreenSpaceGiRuntime};

fn settings(intensity: f64) -> GiSettings {
    GiSettings::new(64, 48, 0.25, 8, intensity).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings(0.8);
    assert_eq!(GiSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["radius"], 0.25);
    assert!(GiSettings::new(64, 48, 0.25, 2, 0.8).is_err());
    assert!(GiSettings::new(64, 48, 0.0, 8, 0.8).is_err());
}

#[test]
fn gi_field_replays() {
    let mut first = ScreenSpaceGiRuntime::new(settings(0.8)).unwrap();
    let mut replay = ScreenSpaceGiRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.3).unwrap(), replay.step(0.3).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.indirect(), replay.indirect());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.indirect().len(), 64 * 48 * 3);
    assert!(first.indirect().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let mut bright = ScreenSpaceGiRuntime::new(settings(1.6)).unwrap();
    bright.step(0.3).unwrap();
    assert_ne!(first.indirect(), bright.indirect());
}

#[test]
fn engine_exposes_screen_space_gi() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.gi_report()["radius"], 0.25);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_gi_intensity_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut a = ScreenSpaceGiRuntime::new(settings(0.8)).unwrap();
    let mut b = ScreenSpaceGiRuntime::new(settings(1.6)).unwrap();
    a.step(0.3).unwrap();
    b.step(0.3).unwrap();
    let pixels = device.render_screen_space_gi(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_screen_space_gi(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let different = device.render_screen_space_gi(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "GI intensity must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "gi-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("gi-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "gi-game".to_string() }
}
