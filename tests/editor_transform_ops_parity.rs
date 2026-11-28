//! Selection-wide editor transform operation contracts.

use keystone::editor_state::EditorState;
use keystone::math3d::Vec3;
use keystone::scene::{Node, Scene, Transform};
use serde_json::json;

fn state_with_nodes() -> EditorState {
    let mut state = EditorState::new(Scene::new("demo"));
    for id in ["a", "b"] {
        let mut node = Node::new("cube").with_id(id).unwrap();
        node.transform = Transform::with_position(Vec3::ZERO).unwrap();
        state.dispatch("/api/node", "POST", Some(&json!({"action": "add", "node": node.to_json()}))).unwrap();
    }
    state.dispatch("/api/selection", "POST", Some(&json!({"ids": ["a", "b"]}))).unwrap();
    state
}

#[test]
fn translate_applies_to_selection_with_one_revision() {
    let mut state = state_with_nodes();
    let revision = state.revision();
    state.dispatch("/api/transform", "POST", Some(&json!({
        "operation": "translate",
        "value": [0.3, 0.0, 0.0],
        "snap": {"translation_step": 0.25, "rotation_step_degrees": 15.0, "scale_step": 0.5},
    }))).unwrap();
    assert_eq!(state.revision(), revision + 1);
    assert!((state.scene().find("a").unwrap().transform.position.x - 0.25).abs() < 1e-9);
    assert!((state.scene().find("b").unwrap().transform.position.x - 0.25).abs() < 1e-9);
}

#[test]
fn scale_and_rotate_are_selection_wide() {
    let mut state = state_with_nodes();
    state.dispatch("/api/transform", "POST", Some(&json!({
        "operation": "scale", "value": [2.0, 2.0, 2.0],
    }))).unwrap();
    assert!((state.scene().find("a").unwrap().transform.scale.x - 2.0).abs() < 1e-9);
    state.dispatch("/api/transform", "POST", Some(&json!({
        "operation": "rotate", "axis": [0.0, 1.0, 0.0], "degrees": 180.0,
    }))).unwrap();
    assert!(state.scene().find("b").unwrap().transform.rotation.w.abs() < 1e-9);
}

#[test]
fn transform_undo_and_redo_restore_all_nodes() {
    let mut state = state_with_nodes();
    state.dispatch("/api/transform", "POST", Some(&json!({
        "operation": "translate", "value": [1.0, 0.0, 0.0],
    }))).unwrap();
    assert_eq!(state.scene().find("a").unwrap().transform.position.x, 1.0);
    state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).unwrap();
    assert_eq!(state.scene().find("a").unwrap().transform.position.x, 0.0);
    assert_eq!(state.scene().find("b").unwrap().transform.position.x, 0.0);
    state.dispatch("/api/history", "POST", Some(&json!({"action": "redo"}))).unwrap();
    assert_eq!(state.scene().find("a").unwrap().transform.position.x, 1.0);
}

#[test]
fn invalid_ids_and_operations_do_not_commit() {
    let mut state = state_with_nodes();
    let revision = state.revision();
    assert!(state.dispatch("/api/transform", "POST", Some(&json!({
        "ids": ["missing"], "operation": "translate", "value": [1.0, 0.0, 0.0],
    }))).is_err());
    assert!(state.dispatch("/api/transform", "POST", Some(&json!({
        "operation": "warp", "value": [1.0, 0.0, 0.0],
    }))).is_err());
    assert_eq!(state.revision(), revision);
}
