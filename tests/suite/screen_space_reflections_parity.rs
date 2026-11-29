//! Screen-space reflection runtime contracts.

use keystone as k;
use k::screen_space_reflections::{SSRRuntime, SSRSettings};

fn settings(intensity: f64) -> SSRSettings {
    SSRSettings::new(64, 48, 16, 0.35, 0.6, intensity).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings(0.8);
    assert_eq!(SSRSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["max_distance"], 16);
    assert!(SSRSettings::new(0, 48, 16, 0.35, 0.6, 0.8).is_err());
    assert!(SSRSettings::new(64, 48, 0, 0.35, 0.6, 0.8).is_err());
}

#[test]
fn ray_results_replay_deterministically() {
    let mut first = SSRRuntime::new(settings(0.8)).unwrap();
    let mut replay = SSRRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.hits().len(), 64 * 48);
    assert!(first.hits().iter().all(|value| value.is_finite() && *value >= 0.0));
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_ssr_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ssr_report()["max_distance"], 16);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_ssr_intensity_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut dim = SSRRuntime::new(settings(0.05)).unwrap();
    let mut bright = SSRRuntime::new(settings(2.0)).unwrap();
    dim.step(1.0 / 60.0).unwrap();
    bright.step(1.0 / 60.0).unwrap();
    let pixels = device.render_ssr(&dim, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_ssr(&dim, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let different = device.render_ssr(&bright, 64, 48).unwrap();
    assert_ne!(pixels, different, "SSR intensity must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ssr-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("ssr-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ssr-game".to_string() }
}
