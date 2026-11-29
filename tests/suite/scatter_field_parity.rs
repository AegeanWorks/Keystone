//! Deterministic procedural scatter contracts.

use keystone as k;
use k::scatter_field::{ScatterRuntime, ScatterSettings};

fn settings() -> ScatterSettings { ScatterSettings::new(8.0, 8.0, 0.5, 17).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(ScatterSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["seed"], 17);
    assert!(ScatterSettings::new(0.0, 8.0, 0.5, 17).is_err());
    assert!(ScatterSettings::new(8.0, 8.0, 0.0, 17).is_err());
}

#[test]
fn scatter_points_replay() {
    let mut first = ScatterRuntime::new(settings()).unwrap();
    let mut replay = ScatterRuntime::from_json(&first.to_json()).unwrap();
    for seed in [3u64, 11, 29] {
        assert_eq!(first.step(seed).unwrap(), replay.step(seed).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 4);
    assert!(!first.points().is_empty());
    assert!(first.points().iter().all(|p| p.x >= 0.0 && p.x <= 8.0 && p.y >= 0.0 && p.y <= 8.0));
    let changed = first.step(101).unwrap();
    assert_ne!(changed["points"], 0);
    let other = ScatterRuntime::new(ScatterSettings::new(8.0, 8.0, 0.5, 18).unwrap()).unwrap();
    assert_ne!(first.points(), other.points());
}

#[test]
fn engine_exposes_scatter_field() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.scatter_report()["seed"], 17);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_scatter_seed_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = ScatterRuntime::new(settings()).unwrap();
    let b = ScatterRuntime::new(ScatterSettings::new(8.0, 8.0, 0.5, 99).unwrap()).unwrap();
    let pixels = device.render_scatter_field(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_scatter_field(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_scatter_field(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "scatter seed must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "scatter-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("scatter-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "scatter-game".to_string() }
}
