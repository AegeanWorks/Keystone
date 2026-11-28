//! Batched editor deletion contracts.

use keystone::editor_state::EditorState;
use keystone::scene::{Node, Scene};
use serde_json::json;

fn seed() -> EditorState {
    let mut state = EditorState::new(Scene::new("demo"));
    for id in ["a", "b", "c"] {
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "add", "node": Node::new("cube").with_id(id).unwrap().to_json(),
        }))).unwrap();
    }
    state.dispatch("/api/selection", "POST", Some(&json!({"ids": ["a", "b"]}))).unwrap();
    state
}

#[test]
fn selection_delete_is_atomic() {
    let mut state = seed();
    let revision = state.revision();
    state.dispatch("/api/node", "POST", Some(&json!({"action": "delete"}))).unwrap();
    assert_eq!(state.revision(), revision + 1);
    assert!(state.scene().find("a").is_none());
    assert!(state.scene().find("b").is_none());
    assert!(state.scene().find("c").is_some());
    assert!(state.selection().is_empty());
}

#[test]
fn delete_undo_and_redo_restore_all_nodes() {
    let mut state = seed();
    state.dispatch("/api/node", "POST", Some(&json!({"action": "delete"}))).unwrap();
    state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).unwrap();
    assert!(state.scene().find("a").is_some());
    assert!(state.scene().find("b").is_some());
    state.dispatch("/api/history", "POST", Some(&json!({"action": "redo"}))).unwrap();
    assert!(state.scene().find("a").is_none());
}

#[test]
fn explicit_ids_override_selection() {
    let mut state = seed();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "delete", "ids": ["c"],
    }))).unwrap();
    assert!(state.scene().find("a").is_some());
    assert!(state.scene().find("c").is_none());
}

#[test]
fn root_and_unknown_ids_do_not_commit() {
    let mut state = seed();
    let revision = state.revision();
    assert!(state.dispatch("/api/node", "POST", Some(&json!({
        "action": "delete", "ids": ["root"],
    }))).is_err());
    assert!(state.dispatch("/api/node", "POST", Some(&json!({
        "action": "delete", "ids": ["missing"],
    }))).is_err());
    assert_eq!(state.revision(), revision);
}
