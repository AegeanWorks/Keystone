//! Deterministic planar reflection contracts.

use keystone as k;
use k::planar_reflection::{PlanarRuntime, PlanarSettings};

fn settings() -> PlanarSettings { PlanarSettings::new(64, 48, 0.5, 0.8).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(PlanarSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["plane"], 0.5);
    assert!(PlanarSettings::new(0, 48, 0.5, 0.8).is_err());
    assert!(PlanarSettings::new(64, 48, 0.5, -0.8).is_err());
}

#[test]
fn reflection_field_replays() {
    let mut first = PlanarRuntime::new(settings()).unwrap();
    let mut replay = PlanarRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.2).unwrap(), replay.step(0.2).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 4);
    assert_eq!(first.offsets().len(), 64 * 48);
    assert!(first.offsets().iter().all(|v| v.0.is_finite() && v.1.is_finite()));
    assert!(first.step(f64::NAN).is_err());
    let other = PlanarRuntime::new(PlanarSettings::new(64, 48, 0.9, 0.8).unwrap()).unwrap();
    assert_ne!(first.offsets(), other.offsets());
}

#[test]
fn engine_exposes_planar_reflection() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.planar_report()["plane"], 0.5);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_planar_plane_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = PlanarRuntime::new(settings()).unwrap();
    let b = PlanarRuntime::new(PlanarSettings::new(64, 48, 0.9, 0.8).unwrap()).unwrap();
    let pixels = device.render_planar_reflection(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_planar_reflection(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_planar_reflection(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "plane height must change reflection pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "planar-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("planar-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "planar-game".to_string() }
}
