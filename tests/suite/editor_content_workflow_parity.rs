//! Editor content workflow contracts: variants, history and browser.

use keystone as k;
use k::editor_content_workflow::{ContentDocument, ContentDocumentWorkspace, DocumentVariant};
use k::editor_widgets::WidgetFrame;
use k::prefab::Prefab;
use k::scene::{Node, Scene};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn prefab_document() -> ContentDocument {
    let mut scene = Scene::new("demo");
    let node = Node::new("cube").with_id("cube").unwrap();
    scene.add(node).unwrap();
    let prefab = Prefab::from_scene(&scene, "door").unwrap();
    ContentDocument::new("door.kprefab", "prefab", prefab.to_json()).unwrap()
}

fn red_variant() -> DocumentVariant {
    let mut overrides = BTreeMap::new();
    overrides.insert("roots/cube/visible".to_string(), json!(false));
    overrides.insert("roots/cube/transform/position".to_string(), json!([1.0, 2.0, 3.0]));
    DocumentVariant::new("red", overrides).unwrap()
}

#[test]
fn variants_resolve_and_round_trip() {
    let mut document = prefab_document();
    let base = document.resolve().unwrap();
    assert_eq!(base["roots"][0]["visible"], true);
    document.add_variant(red_variant()).unwrap();
    document.set_active_variant(Some("red")).unwrap();
    let resolved = document.resolve().unwrap();
    assert_eq!(resolved["roots"][0]["visible"], false);
    assert_eq!(resolved["roots"][0]["transform"]["position"], json!([1.0, 2.0, 3.0]));
    assert_eq!(base, document.resolve_base().unwrap());
    let restored = ContentDocument::from_json(&document.to_json()).unwrap();
    assert_eq!(restored, document);
    assert_eq!(restored.report(), document.report());
    assert!(document.set_active_variant(Some("missing")).is_err());
}

#[test]
fn invalid_variant_paths_are_rejected() {
    let mut document = prefab_document();
    let mut overrides = BTreeMap::new();
    overrides.insert("roots/missing/visible".to_string(), json!(false));
    assert!(document.add_variant(DocumentVariant::new("bad", overrides).unwrap()).is_err());
    assert!(DocumentVariant::new("", BTreeMap::new()).is_err());
}

#[test]
fn workspace_undo_redo_spans_multiple_documents() {
    let mut workspace = ContentDocumentWorkspace::new();
    workspace.open(prefab_document()).unwrap();
    let mut scene = Scene::new("level");
    scene.add(Node::new("light").with_id("light").unwrap()).unwrap();
    workspace.open(ContentDocument::new("level.scene", "scene", scene.to_json()).unwrap()).unwrap();
    assert_eq!(workspace.report()["documents"], 2);
    workspace.edit("door.kprefab", |document| {
        document.add_variant(red_variant())?;
        document.set_active_variant(Some("red"))
    }).unwrap();
    workspace.edit("level.scene", |document| {
        document.add_variant(DocumentVariant::new("night", BTreeMap::new())?)
    }).unwrap();
    assert_eq!(workspace.document("door.kprefab").unwrap().variants().len(), 1);
    workspace.undo().unwrap();
    assert_eq!(workspace.document("level.scene").unwrap().variants().len(), 0);
    assert_eq!(workspace.document("door.kprefab").unwrap().variants().len(), 1);
    workspace.undo().unwrap();
    assert_eq!(workspace.document("door.kprefab").unwrap().variants().len(), 0);
    workspace.redo().unwrap();
    workspace.redo().unwrap();
    assert_eq!(workspace.document("door.kprefab").unwrap().variants().len(), 1);
    assert_eq!(workspace.document("level.scene").unwrap().variants().len(), 1);
}

#[test]
fn workspace_persists_and_reports() {
    let mut workspace = ContentDocumentWorkspace::new();
    workspace.open(prefab_document()).unwrap();
    let encoded = workspace.to_json();
    let restored = ContentDocumentWorkspace::from_json(&encoded).unwrap();
    assert_eq!(restored, workspace);
    assert_eq!(restored.report(), workspace.report());
    assert!(workspace.undo().is_err());
    assert!(ContentDocumentWorkspace::from_json(&json!({"documents": "bad"})).is_err());
    let empty: Value = workspace.document("missing").map(|_| json!({})).unwrap_or(json!(null));
    assert_eq!(empty, json!(null));
}

#[test]
fn browser_lists_open_documents() {
    let mut workspace = ContentDocumentWorkspace::new();
    workspace.open(prefab_document()).unwrap();
    let cards = workspace.refresh_browser(400, 300).unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].name, "door.kprefab");
    let mut frame = WidgetFrame::empty();
    workspace.apply_to_browser(&mut frame, 400, 300).unwrap();
    assert_eq!(frame.cards.len(), 1);
    assert!(workspace.refresh_browser(0, 300).is_err());
}

#[test]
fn editor_surface_wires_content_workspace() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.content_workspace.open(prefab_document()).unwrap();
    surface.refresh_content_browser(400, 300).unwrap();
    assert_eq!(surface.widgets.cards.len(), 1);
    assert_eq!(surface.report()["content_workspace"]["documents"], 1);
}
#[cfg(feature = "gpu")]
#[test]
fn hardware_content_browser_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut workspace = ContentDocumentWorkspace::new();
    workspace.open(prefab_document()).unwrap();
    let mut frame = WidgetFrame::empty();
    workspace.apply_to_browser(&mut frame, 64, 48).unwrap();
    let gui = k::gui_widgets::build_gui_frame(&frame, 64, 48).unwrap();
    let pixels = device.render_editor_gui(&gui, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&gui, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}
