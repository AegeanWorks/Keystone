//! Deterministic wind field contracts.

use keystone as k;
use k::wind_field::{WindRuntime, WindSettings};

fn settings() -> WindSettings { WindSettings::new(64, 48, 1.5, 0.5).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(WindSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["strength"], 1.5);
    assert!(WindSettings::new(0, 48, 1.5, 0.5).is_err());
    assert!(WindSettings::new(64, 48, -1.5, 0.5).is_err());
}

#[test]
fn wind_field_replays() {
    let mut first = WindRuntime::new(settings()).unwrap();
    let mut replay = WindRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.25).unwrap(), replay.step(0.25).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.vectors().len(), 64 * 48);
    assert!(first.vectors().iter().all(|v| v.0.is_finite() && v.1.is_finite()));
    assert!(first.step(f64::NAN).is_err());
    let later = first.step(2.0).unwrap();
    assert_ne!(later["time"], 0.25);
}

#[test]
fn engine_exposes_wind_field() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.wind_report()["strength"], 1.5);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_wind_time_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut early = WindRuntime::new(settings()).unwrap();
    let mut late = WindRuntime::new(settings()).unwrap();
    early.step(0.1).unwrap();
    late.step(3.0).unwrap();
    let pixels = device.render_wind_field(&early, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_wind_field(&early, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_wind_field(&late, 64, 48).unwrap();
    assert_ne!(pixels, different, "wind time must change field pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "wind-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("wind-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "wind-game".to_string() }
}
