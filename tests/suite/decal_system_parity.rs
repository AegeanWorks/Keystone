//! Deterministic decal projection contracts.

use keystone as k;
use k::decal_system::{DecalDefinition, DecalRuntime};
use k::math3d::Vec3;
#[cfg(feature = "gpu")]
use serde_json::json;

fn def(id: &str, color: [f64; 3]) -> DecalDefinition {
    DecalDefinition::new(id, Vec3::new(0.2, 0.0, 0.3), Vec3::new(0.5, 0.25, 0.4),
        Vec3::new(color[0], color[1], color[2]), 1.0, 0.8).unwrap()
}

#[test]
fn definitions_serialize_and_validate() {
    let d = def("scorch", [0.4, 0.1, 0.05]);
    assert_eq!(DecalDefinition::from_json(&d.to_json()).unwrap(), d);
    assert_eq!(d.report()["id"], "scorch");
    assert!(DecalDefinition::new("bad", Vec3::ZERO, Vec3::ZERO, Vec3::ONE, 0.0, 1.0).is_err());
    assert!(DecalRuntime::new(vec![]).is_err());
}

#[test]
fn lifetime_and_emission_replay() {
    let mut first = DecalRuntime::new(vec![def("a", [1.0, 0.0, 0.0])]).unwrap();
    assert_eq!(first.report()["active"], 0);
    first.emit("a").unwrap();
    assert_eq!(first.report()["active"], 1);
    let mut replay = DecalRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.1).unwrap(), replay.step(0.1).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.emit("missing").is_err());
    assert!(first.step(0.0).is_err());
    for _ in 0..8 { first.step(0.1).unwrap(); }
    assert_eq!(first.report()["active"], 0);
}

#[test]
fn engine_exposes_decal_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.decal_report()["active"], 0);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_decals_change_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut runtime = DecalRuntime::new(vec![def("a", [1.0, 0.0, 0.0])]).unwrap();
    let empty = device.render_decals(&runtime, 64, 48).unwrap();
    runtime.emit("a").unwrap();
    runtime.step(0.01).unwrap();
    let pixels = device.render_decals(&runtime, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_decals(&runtime, 64, 48).unwrap());
    assert_ne!(pixels, empty, "emitted decal must change pixels");
    let difference: u64 = pixels.iter().zip(empty.iter()).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64).sum();
    assert!(difference > 0);
    let _ = json!(difference);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "decal-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("decal-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "decal-game".to_string() }
}

