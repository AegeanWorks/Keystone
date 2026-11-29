//! GPU-driven terrain clipmap streaming contracts.

use keystone as k;
use k::math3d::Vec3;
use k::terrain_clipmap::{build_frame, select_lod, terrain_height, ClipmapFrame, ClipmapSettings, TileKey};

fn settings() -> ClipmapSettings {
    ClipmapSettings::new(4, 3, 8, 1.5, 7).unwrap()
}

#[test]
fn settings_and_frames_serialize_and_replay() {
    let s = settings();
    assert_eq!(ClipmapSettings::from_json(&s.to_json()).unwrap(), s);
    assert!(ClipmapSettings::new(0, 3, 8, 1.5, 7).is_err());
    let frame = build_frame(&s, Vec3::ZERO).unwrap();
    assert_eq!(frame.tiles.len(), 48);
    assert_eq!(frame, build_frame(&s, Vec3::ZERO).unwrap());
    assert_eq!(ClipmapFrame::from_json(&frame.to_json()).unwrap(), frame);
    assert_eq!(frame.report()["tiles"], 48);
    assert!(frame.tiles.contains(&k::terrain_clipmap::ClipmapTile {
        key: TileKey { level: 0, x: 0, y: 0 },
        center: Vec3::new(-16.0, 0.0, -16.0), lod: 0,
    }));
}

#[test]
fn lod_selection_is_camera_dependent_and_deterministic() {
    let s = settings();
    let near = build_frame(&s, Vec3::ZERO).unwrap();
    let far = build_frame(&s, Vec3::new(200.0, 0.0, 0.0)).unwrap();
    assert_ne!(near.report(), far.report());
    let center = Vec3::new(-16.0, 0.0, -16.0);
    assert_eq!(select_lod(&s, Vec3::ZERO, center),
        select_lod(&s, Vec3::ZERO, center));
    assert!(select_lod(&s, Vec3::new(200.0, 0.0, 0.0), center) >=
        select_lod(&s, Vec3::ZERO, center));
    assert!(terrain_height(1.0, 2.0, 7).is_finite());
    assert_eq!(terrain_height(1.0, 2.0, 7), terrain_height(1.0, 2.0, 7));
}

#[test]
fn engine_exposes_clipmap_settings() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.clipmap_report()["levels"], 3);
    assert_eq!(engine.clipmap_report()["tile_size"], 8);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "clipmap-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("clipmap-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "clipmap-game".to_string() }
}
#[cfg(feature = "gpu")]
#[test]
fn hardware_clipmap_lod_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let s = settings();
    let near = build_frame(&s, Vec3::ZERO).unwrap();
    let far = build_frame(&s, Vec3::new(200.0, 0.0, 0.0)).unwrap();
    let (pixels, lods) = device.render_clipmap(&s, &near, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(lods.len(), near.tiles.len());
    assert_eq!((pixels.clone(), lods.clone()),
        device.render_clipmap(&s, &near, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let (far_pixels, far_lods) = device.render_clipmap(&s, &far, 64, 48).unwrap();
    assert_ne!(lods, far_lods, "camera position must change compute LODs");
    assert_ne!(pixels, far_pixels, "LOD change must alter rendered pixels");
}

