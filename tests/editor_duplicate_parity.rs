//! Deterministic editor duplication contracts.

use keystone::editor_state::EditorState;
use keystone::scene::{Node, Scene};
use serde_json::json;

fn seed() -> EditorState {
    let mut state = EditorState::new(Scene::new("demo"));
    let mut child = Node::new("child").with_id("child-a").unwrap();
    child.name = "child".to_string();
    let mut parent = Node::new("parent").with_id("parent").unwrap();
    parent.children.push(child);
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "add", "node": parent.to_json(),
    }))).unwrap();
    state.dispatch("/api/selection", "POST", Some(&json!({"ids": ["parent"]}))).unwrap();
    state
}

#[test]
fn duplicate_remaps_subtree_ids_with_one_revision() {
    let mut state = seed();
    let revision = state.revision();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "duplicate", "ids": ["parent"],
    }))).unwrap();
    assert_eq!(state.revision(), revision + 1);
    assert!(state.scene().find("parent-copy").is_some());
    let copy = state.scene().find("parent-copy").unwrap();
    assert_eq!(copy.children.len(), 1);
    assert_eq!(copy.children[0].id, "parent-copy-0");
    assert!(state.scene().find("child-a").is_some());
}

#[test]
fn duplicate_undo_and_redo_are_atomic() {
    let mut state = seed();
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "duplicate", "ids": ["parent"],
    }))).unwrap();
    state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).unwrap();
    assert!(state.scene().find("parent-copy").is_none());
    assert!(state.scene().find("parent-copy-0").is_none());
    state.dispatch("/api/history", "POST", Some(&json!({"action": "redo"}))).unwrap();
    assert!(state.scene().find("parent-copy").is_some());
}

#[test]
fn repeated_duplicates_avoid_id_collisions() {
    let mut state = seed();
    for _ in 0..2 {
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "duplicate", "ids": ["parent"],
        }))).unwrap();
    }
    assert!(state.scene().find("parent-copy").is_some());
    assert!(state.scene().find("parent-copy-2").is_some());
}

#[test]
fn invalid_duplicate_requests_do_not_commit() {
    let mut state = seed();
    let revision = state.revision();
    assert!(state.dispatch("/api/node", "POST", Some(&json!({
        "action": "duplicate", "ids": ["missing"],
    }))).is_err());
    assert_eq!(state.revision(), revision);
}
