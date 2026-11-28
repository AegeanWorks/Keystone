//! Interactive node-graph pointer gesture contracts.

use keystone as k;
use k::editor_interaction::{hit_test, EditorInteraction, PointerButton, PointerEvent, PointerPhase};
use k::node_graph_editor::{GraphNode, NodeGraph, NodeKind};

fn graph() -> NodeGraph {
    let mut g = NodeGraph::new();
    g.add_node(GraphNode::new("a", NodeKind::Mesh, [20.0, 40.0]).unwrap()).unwrap();
    g.add_node(GraphNode::new("b", NodeKind::Material, [220.0, 40.0]).unwrap()).unwrap();
    g
}

fn event(phase: PointerPhase, x: f64, y: f64) -> PointerEvent {
    PointerEvent::new(phase, PointerButton::Left, x, y).unwrap()
}

#[test]
fn pointer_hit_test_finds_nearest_node() {
    let g = graph();
    assert_eq!(hit_test(&g, [25.0, 45.0], 30.0), Some("a".to_string()));
    assert_eq!(hit_test(&g, [225.0, 45.0], 30.0), Some("b".to_string()));
    assert_eq!(hit_test(&g, [1000.0, 1000.0], 10.0), None);
}

#[test]
fn drag_gesture_moves_node_and_is_undoable() {
    let mut editor = EditorInteraction::new(graph());
    editor.pointer(&event(PointerPhase::Down, 25.0, 45.0)).unwrap();
    assert_eq!(editor.hovered(), Some("a".to_string()));
    editor.pointer(&event(PointerPhase::Move, 120.0, 140.0)).unwrap();
    assert_eq!(editor.graph().nodes["a"].position, [115.0, 135.0]);
    editor.pointer(&event(PointerPhase::Up, 120.0, 140.0)).unwrap();
    assert_eq!(editor.history().undo_depth(), 1);
    editor.undo().unwrap();
    assert_eq!(editor.graph().nodes["a"].position, [20.0, 40.0]);
}

#[test]
fn dragging_from_port_creates_an_edge() {
    let mut editor = EditorInteraction::new(graph());
    // Port on node a is at its right edge (x + 180, y + 10).
    editor.pointer(&event(PointerPhase::Down, 200.0, 50.0)).unwrap();
    editor.pointer(&event(PointerPhase::Move, 225.0, 45.0)).unwrap();
    editor.pointer(&event(PointerPhase::Up, 225.0, 45.0)).unwrap();
    assert_eq!(editor.graph().edges.len(), 1);
    assert_eq!(editor.graph().edges[0].from, "a");
    assert_eq!(editor.graph().edges[0].to, "b");
}

#[test]
fn property_edits_are_undoable() {
    let mut editor = EditorInteraction::new(graph());
    editor.set_property("a", "metallic", "0.5").unwrap();
    assert_eq!(editor.graph().nodes["a"].properties["metallic"], "0.5");
    assert_eq!(editor.history().undo_depth(), 1);
    editor.undo().unwrap();
    assert!(editor.graph().nodes["a"].properties.is_empty());
    assert!(editor.set_property("missing", "k", "v").is_err());
}

#[test]
fn interaction_report_is_stable() {
    let editor = EditorInteraction::new(graph());
    assert_eq!(editor.report(), editor.report());
    assert_eq!(PointerPhase::as_str_static(), "down|move|up");
    assert!(PointerEvent::new(PointerPhase::Down, PointerButton::Right, 0.0, 0.0).is_ok());
}

#[cfg(feature = "window")]
#[test]
fn native_window_dispatches_pointer_gestures() {
    let config = k::window_surface::WindowConfig::new("gesture", 640, 480).unwrap();
    let Some(window) = k::window_surface::NativeWindow::new(&config) else {
        println!("no display; skipping window gesture check");
        return;
    };
    let mut surface = k::window_surface::EditorSurface::new(config);
    surface.set_interaction_graph(graph());
    window.dispatch_pointer(&mut surface, k::window_surface::PointerButton::Left, 25.0, 45.0, true);
    assert_eq!(surface.interaction().hovered(), Some("a".to_string()));
}
