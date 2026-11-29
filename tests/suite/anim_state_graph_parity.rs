//! Deterministic animation state-graph runtime contracts.

use keystone as k;
use k::animation::AnimationClip;
use k::animation_state::Parameter;
use k::anim_state_graph::{AnimControllerGraph, AnimStateEditor, AnimStateNode, AnimStateRuntime, AnimTransitionEdge};
use serde_json::json;

fn graph() -> AnimControllerGraph {
    let mut graph = AnimControllerGraph::new();
    graph.add_state(AnimStateNode::new("run", AnimationClip::empty("run").unwrap(), [200.0, 10.0]).unwrap()).unwrap();
    graph.add_transition(AnimTransitionEdge::new("idle", "run", "speed", "greater", 0.5, 0.1).unwrap()).unwrap();
    graph.set_parameter("speed", Parameter::Float(0.0));
    graph
}

#[test]
fn controller_graph_round_trips_and_builds_machine() {
    let mut graph = graph();
    let encoded = graph.to_json();
    assert_eq!(AnimControllerGraph::from_json(&encoded).unwrap(), graph);
    assert_eq!(AnimControllerGraph::from_json(&encoded).unwrap().report(), graph.report());
    assert!(graph.build_machine().is_ok());
    assert!(graph.add_state(AnimStateNode::new("idle", AnimationClip::empty("idle").unwrap(), [0.0, 0.0]).unwrap()).is_err());
    assert!(AnimTransitionEdge::new("idle", "run", "speed", "bad", 0.0, 0.1).is_err());
    assert!(AnimControllerGraph::from_json(&json!({"states": "bad"})).is_err());
}

#[test]
fn fixed_step_evaluation_is_deterministic() {
    let mut runtime = AnimStateRuntime::new(graph(), 1.0 / 60.0).unwrap();
    let _first = runtime.step().unwrap();
    let second = runtime.step().unwrap();
    assert_eq!(second["state"], "idle");
    assert_eq!(second["tick"], 2);
    assert_eq!(second["step"], 1.0 / 60.0);
    assert_eq!(runtime.trace(), second["trace"].clone());
    let mut replay = AnimStateRuntime::new(graph(), 1.0 / 60.0).unwrap();
    replay.step().unwrap();
    replay.step().unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert!(AnimStateRuntime::new(graph(), 0.0).is_err());
}

#[test]
fn parameter_transition_changes_state_at_fixed_step() {
    let mut runtime = AnimStateRuntime::new(graph(), 1.0 / 60.0).unwrap();
    assert_eq!(runtime.step().unwrap()["state"], "idle");
    runtime.set_parameter("speed", Parameter::Float(1.0)).unwrap();
    let moved = runtime.step().unwrap();
    assert_eq!(moved["state"], "run");
    assert!(runtime.trace().as_array().unwrap().iter().any(|line| line.as_str().unwrap().contains("run")));
}

#[test]
fn editor_edits_undo_and_draw_through_widgets() {
    let mut editor = AnimStateEditor::new(graph());
    editor.add_state("jump", [400.0, 200.0]).unwrap();
    editor.move_state("jump", [420.0, 220.0]).unwrap();
    editor.set_state_property("jump", "speed", "1.5").unwrap();
    editor.add_transition("idle", "jump", "jump", "trigger", 0.0, 0.05).unwrap();
    assert_eq!(editor.graph().states.len(), 3);
    for _ in 0..4 { editor.undo().unwrap(); }
    assert_eq!(editor.graph().states.len(), 2);
    editor.redo().unwrap();
    assert_eq!(editor.graph().states.len(), 3);
    let frame = editor.to_gui_frame(800.0, 600.0).unwrap();
    assert!(frame.widgets.len() >= 3);
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&json!("script-node")));
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&json!("script-link")));
    assert!(k::gui_widgets::pick_gui_widget(&frame, 60.0, 50.0).is_some());
    assert!(editor.to_gui_frame(0.0, 600.0).is_err());
}

#[test]
fn engine_runtime_ticks_animation_state_graph() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    let before = engine.anim_state_report()["tick"].as_u64().unwrap();
    engine.tick(None).unwrap();
    assert!(engine.anim_state_report()["tick"].as_u64().unwrap() > before);
}

#[test]
fn editor_surface_draws_and_picks_anim_widgets() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.anim_editor.add_state("jump", [40.0, 40.0]).unwrap();
    surface.rebuild_anim_gui(800, 600).unwrap();
    assert!(surface.report()["anim_gui"]["widgets"].as_u64().unwrap() >= 2);
    assert!(surface.pick_anim_gui(60.0, 20.0).is_some());
    assert!(surface.rebuild_anim_gui(0, 600).is_err());
}
#[cfg(feature = "gpu")]
#[test]
fn hardware_anim_state_graph_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let editor = AnimStateEditor::new(graph());
    let frame = editor.to_gui_frame(64.0, 48.0).unwrap();
    let pixels = device.render_editor_gui(&frame, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&frame, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "anim-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("anim-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "anim-game".to_string() }
}

