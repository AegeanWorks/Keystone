//! Deterministic asset hot-reload contracts.

use keystone as k;
use k::asset_hot_reload::HotReloadPipeline;
use std::collections::BTreeMap;

fn contents(entries: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    entries.iter().map(|(path, bytes)| (path.to_string(), bytes.to_vec())).collect()
}

fn make_pipeline() -> HotReloadPipeline {
    let mut pipeline = HotReloadPipeline::new();
    pipeline.register("textures/base.png", "texture", &[]).unwrap();
    pipeline.register("materials/mid.mat", "material", &["textures/base.png"]).unwrap();
    pipeline.register("scenes/leaf.scene", "scene", &["materials/mid.mat"]).unwrap();
    pipeline
}

fn initial() -> BTreeMap<String, Vec<u8>> {
    contents(&[
        ("textures/base.png", b"v1"),
        ("materials/mid.mat", b"m1"),
        ("scenes/leaf.scene", b"s1"),
    ])
}

#[test]
fn content_hashes_detect_changes_deterministically() {
    let mut pipeline = make_pipeline();
    let first = pipeline.scan(&initial()).unwrap();
    assert_eq!(first.revision, 1);
    assert_eq!(first.events.len(), 3);
    assert!(first.events.iter().all(|event| event.reason == "added"));
    let unchanged = pipeline.scan(&initial()).unwrap();
    assert!(unchanged.events.is_empty());
    assert_eq!(unchanged.revision, 2);
    let mut changed = initial();
    changed.insert("textures/base.png".to_string(), b"v2".to_vec());
    let tick = pipeline.scan(&changed).unwrap();
    let event = tick.events.iter().find(|event| event.path == "textures/base.png").unwrap();
    assert_eq!(event.reason, "modified");
    assert_ne!(event.hash, first.events.iter()
        .find(|event| event.path == "textures/base.png").unwrap().hash);
    assert!(pipeline.scan(&changed).unwrap().events.is_empty());
}

#[test]
fn dependency_invalidation_is_transitive_and_stable() {
    let mut pipeline = make_pipeline();
    pipeline.scan(&initial()).unwrap();
    let mut changed = initial();
    changed.insert("textures/base.png".to_string(), b"v2".to_vec());
    let tick = pipeline.scan(&changed).unwrap();
    let reason = |path: &str| tick.events.iter()
        .find(|event| event.path == path).unwrap().reason.clone();
    assert_eq!(reason("textures/base.png"), "modified");
    assert_eq!(reason("materials/mid.mat"), "invalidated");
    assert_eq!(reason("scenes/leaf.scene"), "invalidated");
    let mut replay = make_pipeline();
    replay.scan(&initial()).unwrap();
    assert_eq!(replay.scan(&changed).unwrap().report(), tick.report());
}

#[test]
fn removed_assets_are_detected() {
    let mut pipeline = make_pipeline();
    pipeline.scan(&initial()).unwrap();
    let mut missing = initial();
    missing.remove("textures/base.png");
    let tick = pipeline.scan(&missing).unwrap();
    assert_eq!(tick.events.iter()
        .find(|event| event.path == "textures/base.png").unwrap().reason, "removed");
    assert!(tick.events.iter().any(|event| event.reason == "invalidated"));
    assert!(pipeline.register("new.png", "texture", &[]).is_ok());
    assert!(pipeline.register("new.png", "texture", &[]).is_err());
}

#[test]
fn browser_refresh_produces_asset_cards() {
    let mut pipeline = make_pipeline();
    pipeline.scan(&initial()).unwrap();
    let cards = pipeline.refresh_browser(400, 300).unwrap();
    assert_eq!(cards.len(), 3);
    assert!(cards.iter().any(|card| card.name == "textures/base.png"));
    let mut frame = k::editor_widgets::WidgetFrame::empty();
    pipeline.apply_to_browser(&mut frame, 400, 300).unwrap();
    assert_eq!(frame.cards.len(), 3);
    assert!(pipeline.report()["revision"].as_u64().unwrap() >= 1);
    assert!(pipeline.refresh_browser(0, 300).is_err());
}

#[test]
fn editor_surface_refreshes_asset_browser() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.asset_reload.register("icon.png", "texture", &[]).unwrap();
    let tick = surface.scan_assets(&contents(&[("icon.png", b"data")])).unwrap();
    assert_eq!(tick.events.len(), 1);
    surface.refresh_asset_browser(400, 300).unwrap();
    assert_eq!(surface.widgets.cards.len(), 1);
    assert_eq!(surface.report()["asset_reload"]["revision"], 1);
}

#[test]
fn engine_exposes_hot_reload_report() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.hot_reload_report()["revision"], 0);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_refreshed_browser_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut pipeline = make_pipeline();
    pipeline.scan(&initial()).unwrap();
    let mut frame = k::editor_widgets::WidgetFrame::empty();
    pipeline.apply_to_browser(&mut frame, 64, 48).unwrap();
    let gui = k::gui_widgets::build_gui_frame(&frame, 64, 48).unwrap();
    let pixels = device.render_editor_gui(&gui, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&gui, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "reload-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("reload-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "reload-game".to_string() }
}

