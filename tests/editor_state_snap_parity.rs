//! Editor state transform snapping integration contracts.

use keystone::editor_state::EditorState;
use keystone::math3d::{Quat, Vec3};
use keystone::scene::{Node, Scene, Transform};
use serde_json::json;

fn node(id: &str, transform: Transform) -> serde_json::Value {
    let mut node = Node::new("cube").with_id(id).unwrap();
    node.transform = transform;
    node.to_json()
}

fn snap() -> serde_json::Value {
    json!({"translation_step": 0.25, "rotation_step_degrees": 15.0, "scale_step": 0.5})
}

#[test]
fn node_add_can_opt_into_transform_snapping() {
    let mut state = EditorState::new(Scene::new("demo"));
    let transform = Transform::new(
        Vec3::new(1.13, 0.0, 0.0),
        Quat::from_axis_angle(Vec3::UP, 359.0_f64.to_radians()).unwrap(),
        Vec3::new(1.0, 1.26, 1.0),
    ).unwrap();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "add",
        "node": node("cube-1", transform),
        "snap": snap(),
    }))).unwrap();
    let stored = state.scene().find("cube-1").unwrap().transform;
    assert!((stored.position.x - 1.25).abs() < 1e-9);
    assert!((stored.scale.y - 1.5).abs() < 1e-9);
    assert!((stored.rotation.w - 1.0).abs() < 1e-9, "{:?}", stored.rotation);
}

#[test]
fn node_update_without_snap_keeps_existing_behavior() {
    let mut state = EditorState::new(Scene::new("demo"));
    let transform = Transform::with_position(Vec3::new(1.13, 0.0, 0.0)).unwrap();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "add", "node": node("cube-1", transform),
    }))).unwrap();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "update", "id": "cube-1",
        "node": node("cube-1", Transform::with_position(Vec3::new(2.11, 0.0, 0.0)).unwrap()),
    }))).unwrap();
    assert!((state.scene().find("cube-1").unwrap().transform.position.x - 2.11).abs() < 1e-9);
}

#[test]
fn invalid_snap_settings_are_rejected_without_committing() {
    let mut state = EditorState::new(Scene::new("demo"));
    let revision = state.revision();
    assert!(state.dispatch("/api/node", "POST", Some(&json!({
        "action": "add",
        "node": node("cube-1", Transform::default()),
        "snap": {"translation_step": 0},
    }))).is_err());
    assert_eq!(state.revision(), revision);
    assert!(state.scene().find("cube-1").is_none());
}

#[test]
fn snapping_and_undo_restore_the_unsnapped_previous_state() {
    let mut state = EditorState::new(Scene::new("demo"));
    let transform = Transform::with_position(Vec3::new(1.13, 0.0, 0.0)).unwrap();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "add", "node": node("cube-1", transform),
    }))).unwrap();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "update", "id": "cube-1",
        "node": node("cube-1", Transform::with_position(Vec3::new(2.11, 0.0, 0.0)).unwrap()),
        "snap": snap(),
    }))).unwrap();
    assert!((state.scene().find("cube-1").unwrap().transform.position.x - 2.0).abs() < 1e-9);
    state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).unwrap();
    assert!((state.scene().find("cube-1").unwrap().transform.position.x - 1.13).abs() < 1e-9);
}
