//! Inspector, timeline and asset-browser widget contracts.

use keystone as k;
use k::editor_widgets::{
    asset_cards, inspector_rows, pick_card, scrub, timeline_layout, widget_mesh, WidgetFrame,
};
use k::editor_state::EditorState;
use k::math3d::Vec3;
use k::geometry::Material;
use k::scene::Transform;
use k::window_surface::EditorSurface;

fn transform() -> Transform {
    Transform::with_position(Vec3::new(1.0, 2.0, 3.0)).unwrap()
}

fn events() -> Vec<(f64, String)> {
    vec![(0.5, "hit".to_string()), (1.5, "jump".to_string())]
}

fn assets() -> Vec<(String, String)> {
    vec![
        ("b".to_string(), "mesh".to_string()),
        ("a".to_string(), "texture".to_string()),
        ("c".to_string(), "scene".to_string()),
    ]
}

#[test]
fn inspector_rows_are_labelled_and_deterministic() {
    let rows = inspector_rows(&transform(), Some(Material::default())).unwrap();
    let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
    assert!(labels.contains(&"position"));
    assert!(labels.contains(&"rotation"));
    assert!(labels.contains(&"scale"));
    assert!(rows.iter().all(|r| r.rect.iter().all(|v| v.is_finite())));
    assert_eq!(rows, inspector_rows(&transform(), Some(Material::default())).unwrap());
    assert_eq!(rows[0].report()["label"], "position");
}

#[test]
fn timeline_layout_and_scrub_are_deterministic() {
    let view = timeline_layout(0.75, 2.0, &events(), 320, 80).unwrap();
    assert_eq!(view.playhead, 120.0);
    assert!(view.ticks.len() >= 3);
    assert_eq!(view.tracks.len(), 2);
    assert_eq!(view, timeline_layout(0.75, 2.0, &events(), 320, 80).unwrap());
    assert_eq!(scrub(160.0, 320, 2.0).unwrap(), 1.0);
    assert_eq!(scrub(-10.0, 320, 2.0).unwrap(), 0.0);
    assert!(timeline_layout(0.0, 0.0, &[], 320, 80).is_err());
}

#[test]
fn asset_cards_sort_and_pick_stably() {
    let cards = asset_cards(&assets(), 320, 240).unwrap();
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[0].name, "a");
    assert_eq!(cards[0].kind, "texture");
    let centre = (cards[0].rect[0] + cards[0].rect[2]) * 0.5;
    let centre_y = (cards[0].rect[1] + cards[0].rect[3]) * 0.5;
    assert_eq!(pick_card(&cards, centre, centre_y), Some(0));
    assert_eq!(pick_card(&cards, -10.0, -10.0), None);
}

fn surface() -> EditorSurface {
    let mut surface = EditorSurface::default();
    surface.set_inspector(&transform(), Some(Material::default())).unwrap();
    surface.set_timeline(0.75, 2.0, &events()).unwrap();
    surface.set_assets(&assets()).unwrap();
    surface
}

#[test]
fn surface_exposes_widget_state_and_picking() {
    let mut surface = surface();
    let report = surface.widgets_report();
    assert!(report["inspector"].is_array());
    assert_eq!(report["timeline"]["playhead"], 480.0);
    assert_eq!(report["assets"]["cards"], 3);
    let cards = asset_cards(&assets(), 320, 240).unwrap();
    let centre = (cards[0].rect[0] + cards[0].rect[2]) * 0.5;
    let centre_y = (cards[0].rect[1] + cards[0].rect[3]) * 0.5;
    assert_eq!(surface.pick_widget(centre, centre_y, 320, 240), Some("a".to_string()));
    let frame = WidgetFrame::from(&surface);
    let mesh = widget_mesh(&frame, 320, 240).unwrap();
    assert!(mesh.vertices.len() > 0 && !mesh.indices.is_empty());
}

#[test]
fn editor_state_and_web_routes_expose_widget_routes() {
    let mut state = EditorState::new(k::scene::Scene::new("widgets"));
    assert_eq!(state.dispatch("/api/inspector", "GET", None).unwrap()["schema"], 1);
    assert_eq!(state.dispatch("/api/timeline", "GET", None).unwrap()["schema"], 1);
    assert_eq!(state.dispatch("/api/asset-browser", "GET", None).unwrap()["schema"], 1);
    for route in ["/api/inspector", "/api/timeline", "/api/asset-browser"] {
        assert!(k::web_routes::ROUTES.iter().any(|r| r.0 == route));
        assert!(k::web_routes::dispatch(route, "GET", None).is_ok());
    }
    assert_eq!(k::web_routes::ROUTES.len(), 34);
}

#[cfg(feature = "gpu")]
#[test]
fn wgpu_renders_editor_widgets_deterministically() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else {
        println!("no GPU adapter; skipping widget render check");
        return;
    };
    let frame = WidgetFrame::from(&surface());
    let mesh = widget_mesh(&frame, 64, 48).unwrap();
    let first = device.render_editor_widgets(&mesh, 64, 48).unwrap();
    let second = device.render_editor_widgets(&mesh, 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, second);
    assert_ne!(first, device.render_editor_widgets(&k::editor_gizmo_render::GizmoMesh::default(), 64, 48).unwrap());
}
