//! Deterministic visual-editor authoring contracts.

use keystone as k;
use k::editor_authoring::{gizmo_handles, EditorStatusSnapshot, GizmoMode, ViewportCamera};
use k::editor_state::EditorState;
use k::math3d::Vec3;
use k::scene::{Scene, Transform};

fn cube_scene() -> Scene {
    let mut scene = Scene::new("authoring");
    let mut node = k::scene::Node::new("cube").with_id("cube").unwrap();
    node.transform = Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    scene.add(node).unwrap();
    scene
}

#[test]
fn viewport_camera_is_validated_and_projection_is_reproducible() {
    let viewport = ViewportCamera::default();
    assert_eq!(viewport, ViewportCamera::default());
    let centre = viewport.project(Vec3::ZERO, 640, 480).unwrap();
    assert!((centre[0] - 320.0).abs() < 1.0 && (centre[1] - 240.0).abs() < 1.0);
    assert_eq!(centre, viewport.project(Vec3::ZERO, 640, 480).unwrap());
    let (origin, direction) = viewport.screen_ray(320.0, 240.0, 640, 480).unwrap();
    assert!(origin.x.is_finite() && direction.length() > 0.0);
    assert_eq!((origin, direction), viewport.screen_ray(320.0, 240.0, 640, 480).unwrap());
    assert!(ViewportCamera::new(Vec3::ZERO, 0.0, 0.0, 0.0, 1.0).is_err());
    assert!(ViewportCamera::new(Vec3::ZERO, 0.0, 0.0, 5.0, f64::NAN).is_err());
    assert_eq!(viewport.report()["distance"], 6.0);
}

#[test]
fn gizmo_handles_project_three_deterministic_axes() {
    let viewport = ViewportCamera::default();
    let transform = Transform::default();
    for mode in [GizmoMode::Translate, GizmoMode::Rotate, GizmoMode::Scale] {
        let handles = gizmo_handles(&viewport, mode, &transform, 320, 240).unwrap();
        assert_eq!(handles.len(), 3);
        assert!(handles.iter().all(|h| h.from.iter().all(|v| v.is_finite())));
        assert_eq!(handles, gizmo_handles(&viewport, mode, &transform, 320, 240).unwrap());
        assert_eq!(mode.as_str(), match mode {
            GizmoMode::Translate => "translate", GizmoMode::Rotate => "rotate",
            GizmoMode::Scale => "scale",
        });
    }
}

#[test]
fn editor_status_snapshot_reports_history_and_selection() {
    let status = EditorStatusSnapshot::new(7, 2, 1, 3);
    assert_eq!(status.report()["revision"], 7);
    assert_eq!(status.report()["undo_depth"], 2);
    assert_eq!(status.report()["redo_depth"], 1);
    assert_eq!(status.report()["selection"], 3);
}

#[test]
fn editor_state_exposes_viewport_gizmo_and_status() {
    let mut state = EditorState::new(cube_scene());
    let initial = state.dispatch("/api/viewport", "GET", None).unwrap();
    assert_eq!(initial["schema"], 1);
    let moved = state.dispatch("/api/viewport", "POST", Some(&serde_json::json!({
        "target": [0.0, 1.0, 0.0], "distance": 9.0, "yaw": 0.25, "pitch": 0.1,
    }))).unwrap();
    assert_eq!(moved["distance"], 9.0);
    let gizmo = state.dispatch("/api/gizmo", "GET", None).unwrap();
    assert_eq!(gizmo["handles"].as_array().unwrap().len(), 3);
    state.dispatch("/api/gizmo", "POST", Some(&serde_json::json!({"mode": "scale"}))).unwrap();
    assert_eq!(state.gizmo_mode, GizmoMode::Scale);
    let report = state.report();
    assert!(report["viewport"].is_object());
    assert!(report["status"].is_object());
}

#[test]
fn web_routes_expose_viewport_and_gizmo() {
    assert!(k::web_routes::ROUTES.iter().any(|r| r.0 == "/api/viewport"));
    assert!(k::web_routes::ROUTES.iter().any(|r| r.0 == "/api/gizmo"));
    assert!(k::web_routes::dispatch("/api/viewport", "GET", None).is_ok());
    assert!(k::web_routes::dispatch("/api/gizmo", "GET", None).is_ok());
}

struct AuthoringGame;
impl k::plugin::GameModule for AuthoringGame {
    fn name(&self) -> &str { "authoring-game" }
    fn build_scene(&self) -> k::error::Result<Scene> { Ok(cube_scene()) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "authoring-game".to_string() }
}

#[test]
fn engine_exposes_editor_authoring_state() {
    let engine = k::engine::Engine::new(AuthoringGame, None).unwrap();
    assert!(engine.editor_status()["nodes"].as_u64().unwrap() >= 1);
    assert!(engine.editor_status()["status"]["selection"].as_u64().unwrap() >= 1);
    assert_eq!(engine.editor_viewport(320, 240).unwrap()["width"], 320);
    assert_eq!(engine.editor_gizmo(320, 240).unwrap()["handles"].as_array().unwrap().len(), 3);
    assert!(engine.editor.selection().contains(&"cube".to_string()));
}
