//! Deterministic Verlet cloth contracts.

use keystone as k;
use k::cloth::{ClothRuntime, ClothSettings};
use k::math3d::Vec3;

fn settings() -> ClothSettings {
    ClothSettings::new(16, 12, 0.25, 0.98, 9.81, 3).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(ClothSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["nodes"], 192);
    assert!(ClothSettings::new(16, 12, 0.25, 1.5, 9.81, 3).is_err());
    assert!(ClothSettings::new(16, 12, 0.25, 0.98, 9.81, 0).is_err());
}

#[test]
fn cloth_simulation_replays() {
    let mut first = ClothRuntime::new(settings()).unwrap();
    let mut replay = ClothRuntime::from_json(&first.to_json()).unwrap();
    let initial = ClothRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        let wind = Vec3::new(1.0, 0.5, 0.2);
        assert_eq!(first.step(1.0 / 60.0, wind).unwrap(), replay.step(1.0 / 60.0, wind).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["nodes"], 192);
    assert_eq!(first.report()["pinned"], 16);
    for index in 0..16 {
        let node = &first.nodes()[index];
        let start = &initial.nodes()[index];
        assert_eq!(node.x, start.x);
        assert_eq!(node.y, start.y);
        assert_eq!(node.z, start.z);
    }
    assert!(first.step(0.0, Vec3::ZERO).is_err());

    let mut strong = ClothRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        strong.step(1.0 / 60.0, Vec3::new(8.0, 4.0, 6.0)).unwrap();
    }
    assert!(strong.report()["mean_z"] != first.report()["mean_z"]
        || strong.nodes() != first.nodes(), "stronger wind must move cloth");
}

#[test]
fn engine_exposes_cloth() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.cloth_report()["nodes"], 192);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_cloth_wind_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut a = ClothRuntime::new(settings()).unwrap();
    let mut b = ClothRuntime::new(settings()).unwrap();
    for _ in 0..3 {
        a.step(1.0 / 60.0, Vec3::new(1.0, 0.5, 0.2)).unwrap();
        b.step(1.0 / 60.0, Vec3::new(-4.0, 2.0, 5.0)).unwrap();
    }
    let pixels = device.render_cloth(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_cloth(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    assert_ne!(pixels, device.render_cloth(&b, 64, 48).unwrap());
}


#[test]
fn cloth_replay_preserves_velocity() {
    let mut original = ClothRuntime::new(settings()).unwrap();
    let wind = Vec3::new(1.0, 0.5, 0.2);
    for _ in 0..2 { original.step(1.0 / 60.0, wind).unwrap(); }
    let mut restored = ClothRuntime::from_json(&original.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(original.step(1.0 / 60.0, wind).unwrap(), restored.step(1.0 / 60.0, wind).unwrap());
    }
    assert_eq!(original.nodes(), restored.nodes());
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "cloth-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("cloth-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "cloth-game".to_string() }
}
