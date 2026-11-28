//! Deterministic editor reparenting contracts.

use keystone::editor_state::EditorState;
use keystone::scene::{Node, Scene};
use serde_json::json;

fn seed() -> EditorState {
    let mut state = EditorState::new(Scene::new("demo"));
    let mut parent = Node::new("parent").with_id("a").unwrap();
    parent.children.push(Node::new("child").with_id("a-child").unwrap());
    for node in [parent, Node::new("other").with_id("b").unwrap()] {
        state.dispatch("/api/node", "POST", Some(&json!({
            "action": "add", "node": node.to_json(),
        }))).unwrap();
    }
    state
}

fn reparent(state: &mut EditorState, id: &str, parent: &str) -> Result<serde_json::Value, keystone::KeystoneError> {
    state.dispatch("/api/node", "POST", Some(&json!({
        "action": "reparent", "id": id, "parent": parent,
    })))
}

#[test]
fn reparent_moves_the_node_into_the_new_parent() {
    let mut state = seed();
    let revision = state.revision();
    reparent(&mut state, "b", "a").unwrap();
    assert_eq!(state.revision(), revision + 1);
    assert!(state.scene().find("b").is_some());
    assert!(state.scene().find("a").unwrap().children.iter().any(|node| node.id == "b"));
    assert!(!state.scene().root.children.iter().any(|node| node.id == "b"));
}

#[test]
fn reparent_undo_and_redo_restore_hierarchy() {
    let mut state = seed();
    reparent(&mut state, "b", "a").unwrap();
    state.dispatch("/api/history", "POST", Some(&json!({"action": "undo"}))).unwrap();
    assert!(state.scene().root.children.iter().any(|node| node.id == "b"));
    assert!(!state.scene().find("a").unwrap().children.iter().any(|node| node.id == "b"));
    state.dispatch("/api/history", "POST", Some(&json!({"action": "redo"}))).unwrap();
    assert!(state.scene().find("a").unwrap().children.iter().any(|node| node.id == "b"));
}

#[test]
fn reparent_rejects_root_child_and_cycles() {
    let mut state = seed();
    let revision = state.revision();
    assert!(reparent(&mut state, "root", "a").is_err());
    assert!(reparent(&mut state, "a", "a-child").is_err());
    assert!(reparent(&mut state, "missing", "a").is_err());
    assert!(reparent(&mut state, "b", "missing").is_err());
    assert_eq!(state.revision(), revision);
}

#[test]
fn reparent_can_move_a_node_back_to_root() {
    let mut state = seed();
    reparent(&mut state, "b", "a").unwrap();
    reparent(&mut state, "b", "root").unwrap();
    assert!(state.scene().root.children.iter().any(|node| node.id == "b"));
    assert!(!state.scene().find("a").unwrap().children.iter().any(|node| node.id == "b"));
}
