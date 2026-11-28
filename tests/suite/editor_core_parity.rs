//! Failing-first tests for the pure editor state/event core (no I/O).

use keystone::editor_core::{apply, EditorCoreState, EditorEvent, EditorRejection};
use keystone::math3d::Vec3;
use keystone::scene::{Node, Scene, Transform};

fn core() -> EditorCoreState { EditorCoreState::new(Scene::new("demo")) }

fn node(id: &str) -> Node { Node::new(id).with_id(id).unwrap() }

#[test]
fn add_select_remove_is_a_pure_transition_chain() {
    let state = core();
    assert_eq!(state.revision(), 0);

    let state = apply(&state, EditorEvent::AddNode(node("cube-1"))).unwrap();
    assert_eq!(state.scene().nodes().len(), 2);
    assert_eq!(state.revision(), 1);

    let state = apply(&state, EditorEvent::Select(vec!["cube-1".into()])).unwrap();
    assert_eq!(state.selection(), &["cube-1".to_string()]);
    assert_eq!(state.revision(), 1, "selection must not create an undo snapshot");

    let state = apply(&state, EditorEvent::RemoveNode("cube-1".into())).unwrap();
    assert!(state.selection().is_empty(), "removed nodes must leave the selection");
    assert_eq!(state.scene().nodes().len(), 1);
}

#[test]
fn undo_redo_restore_scene_and_selection() {
    let state = apply(&core(), EditorEvent::AddNode(node("cube-1"))).unwrap();
    let state = apply(&state, EditorEvent::Select(vec!["cube-1".into()])).unwrap();
    let undone = apply(&state, EditorEvent::Undo).unwrap();
    assert_eq!(undone.scene().nodes().len(), 1);
    let redone = apply(&undone, EditorEvent::Redo).unwrap();
    assert_eq!(redone.scene().nodes().len(), 2);
    assert_eq!(redone.revision(), state.revision() + 2);
}

#[test]
fn illegal_events_are_typed_rejections_not_panics() {
    let state = core();
    assert!(matches!(
        apply(&state, EditorEvent::Select(vec!["missing".into()])),
        Err(EditorRejection::UnknownId(_))
    ));
    assert!(matches!(
        apply(&state, EditorEvent::RemoveNode("root".into())),
        Err(EditorRejection::RootRemoval)
    ));
    assert!(matches!(apply(&state, EditorEvent::Undo), Err(EditorRejection::EmptyUndo)));
    assert!(matches!(apply(&state, EditorEvent::Redo), Err(EditorRejection::EmptyRedo)));
    assert!(matches!(
        apply(&state, EditorEvent::UpdateNode("missing".into(), node("x"))),
        Err(EditorRejection::UnknownId(_))
    ));
}

#[test]
fn immutable_transitions_do_not_mutate_the_prior_state() {
    let original = core();
    let added = apply(&original, EditorEvent::AddNode(node("cube"))).unwrap();
    assert_eq!(original.scene().nodes().len(), 1);
    assert_eq!(added.scene().nodes().len(), 2);

    let removed = apply(&added, EditorEvent::RemoveNode("cube".into())).unwrap();
    assert_eq!(added.scene().nodes().len(), 2);
    assert_eq!(removed.scene().nodes().len(), 1);
}

#[test]
fn delta_compaction_preserves_scene_edits_and_undo() {
    let mut state = core();
    for index in 0..1_100 {
        state = apply(&state, EditorEvent::AddNode(node(&format!("n{index}")))).unwrap();
    }
    assert_eq!(state.scene().nodes().len(), 1_101);
    let mut moved = node("n1099");
    moved.transform = Transform::with_position(Vec3::new(4.0, 0.0, 0.0)).unwrap();
    let state = apply(&state, EditorEvent::UpdateNode("n1099".into(), moved)).unwrap();
    let undone = apply(&state, EditorEvent::Undo).unwrap();
    assert_eq!(undone.scene().find("n1099").unwrap().transform.position, Vec3::ZERO);
    assert_eq!(undone.scene().nodes().len(), 1_101);
}

#[test]
fn core_is_deterministic_and_cheap() {
    let mut a = core();
    let mut b = core();
    let start = std::time::Instant::now();
    for index in 0..2_000 {
        a = apply(&a, EditorEvent::AddNode(node(&format!("n{index}")))).unwrap();
        b = apply(&b, EditorEvent::AddNode(node(&format!("n{index}")))).unwrap();
    }
    assert_eq!(a, b);
    assert!(start.elapsed().as_secs_f64() < 10.0, "pure editor transitions must be cheap");
}

#[test]
fn update_node_moves_without_changing_identity() {
    let state = apply(&core(), EditorEvent::AddNode(node("cube"))).unwrap();
    let mut moved = node("cube");
    moved.transform = Transform::with_position(Vec3::new(3.0, 0.0, 0.0)).unwrap();
    let state = apply(&state, EditorEvent::UpdateNode("cube".into(), moved)).unwrap();
    assert_eq!(state.scene().find("cube").unwrap().transform.position.x, 3.0);
}
