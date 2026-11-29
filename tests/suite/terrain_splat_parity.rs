//! Terrain material splatting contracts.

use keystone as k;
use k::math3d::Vec3;
use k::terrain_splat::{SplatDocument, SplatEditor, SplatLayer, SplatRuntime};

fn rock() -> SplatLayer {
    SplatLayer::new("rock", "Rock", Vec3::new(0.5, 0.45, 0.4), 0.9, 0.0, 0.0, 0.2).unwrap()
}

fn grass() -> SplatLayer {
    SplatLayer::new("grass", "Grass", Vec3::new(0.2, 0.5, 0.15), 0.8, 0.0, 1.0, -0.1).unwrap()
}

fn document(swap: bool) -> SplatDocument {
    let layers = if swap {
        let mut red = rock();
        red.color = Vec3::new(0.9, 0.1, 0.1);
        vec![red, grass()]
    } else {
        vec![rock(), grass()]
    };
    SplatDocument::new("alpine", 8, layers).unwrap()
}

#[test]
fn documents_serialize_and_validate() {
    let doc = document(false);
    assert_eq!(SplatDocument::from_json(&doc.to_json()).unwrap(), doc);
    assert_eq!(doc.report()["layers"], 2);
    assert!(SplatDocument::new("bad", 0, vec![rock()]).is_err());
    assert!(SplatLayer::new("bad", "", Vec3::ONE, 0.5, 0.0, 0.0, 0.0).is_err());
}

#[test]
fn fixed_step_masks_replay_and_blend() {
    let mut first = SplatRuntime::new(document(false)).unwrap();
    let mut replay = SplatRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 1);
    assert_eq!(first.mask().len(), 8 * 8);
    let sample = first.sample(0.3, 0.7);
    assert!(sample.color.length() > 0.0);
    assert!(sample.roughness >= 0.0 && sample.roughness <= 1.0);
    assert!(first.step(0.0).is_err());
}

#[test]
fn editor_undo_redo_and_browser() {
    let mut editor = SplatEditor::new(document(false)).unwrap();
    let snow = SplatLayer::new("snow", "Snow", Vec3::new(0.9, 0.9, 0.95), 0.7, 0.0,
        0.8, -0.3).unwrap();
    editor.add_layer(snow).unwrap();
    assert_eq!(editor.report()["layers"], 3);
    editor.undo().unwrap();
    assert_eq!(editor.report()["layers"], 2);
    editor.redo().unwrap();
    assert_eq!(editor.report()["layers"], 3);
    let cards = editor.refresh_browser(400, 300).unwrap();
    assert_eq!(cards.len(), 3);
    assert!(cards.iter().any(|card| card.name == "snow"));
}

#[test]
fn editor_surface_wires_splat_browser() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.splat_editor.add_layer(rock()).unwrap();
    surface.refresh_splat_browser(400, 300).unwrap();
    assert_eq!(surface.widgets.cards.len(), 2);
}

#[test]
fn engine_exposes_splat_runtime() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.splat_report()["layers"], 1);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_splat_colors_change_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut first = SplatRuntime::new(document(false)).unwrap();
    first.step(1.0 / 60.0).unwrap();
    let mut other = SplatRuntime::new(document(true)).unwrap();
    other.step(1.0 / 60.0).unwrap();
    let pixels = device.render_terrain_splat(&first, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_terrain_splat(&first, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let different = device.render_terrain_splat(&other, 64, 48).unwrap();
    assert_ne!(pixels, different, "layer order must change splatted pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "splat-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("splat-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "splat-game".to_string() }
}

