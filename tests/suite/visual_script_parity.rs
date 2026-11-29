//! Deterministic visual-scripting runtime contracts.

use keystone as k;
use keystone::visual_script::{
    ScriptGraph, ScriptNode, ScriptNodeKind, ScriptRuntime, ScriptValue,
    VisualScriptEditor,
};
use serde_json::json;

fn arithmetic_graph() -> ScriptGraph {
    let mut graph = ScriptGraph::new();
    let mut input = ScriptNode::new("x", ScriptNodeKind::Input, [10.0, 10.0]).unwrap();
    input.properties.insert("name".to_string(), "x".to_string());
    let mut constant = ScriptNode::new("two", ScriptNodeKind::Const, [10.0, 70.0]).unwrap();
    constant.properties.insert("value".to_string(), "2".to_string());
    let multiply = ScriptNode::new("m", ScriptNodeKind::Multiply, [200.0, 40.0]).unwrap();
    let mut output = ScriptNode::new("o", ScriptNodeKind::Output, [360.0, 40.0]).unwrap();
    output.properties.insert("name".to_string(), "result".to_string());
    for node in [input, constant, multiply, output] { graph.add_node(node).unwrap(); }
    graph.connect("x", "m", "a").unwrap();
    graph.connect("two", "m", "b").unwrap();
    graph.connect("m", "o", "value").unwrap();
    graph
}

#[test]
fn graph_round_trips_and_validates() {
    let mut graph = arithmetic_graph();
    let encoded = graph.to_json();
    assert_eq!(ScriptGraph::from_json(&encoded).unwrap(), graph);
    assert_eq!(ScriptGraph::from_json(&encoded).unwrap().report(), graph.report());
    assert_eq!(graph.validate().unwrap().len(), 4);
    assert!(ScriptGraph::from_json(&json!({"nodes": "bad", "edges": []})).is_err());
    assert!(graph.add_node(ScriptNode::new("x", ScriptNodeKind::Const, [0.0, 0.0]).unwrap()).is_err());
}

#[test]
fn interpreter_is_fixed_step_and_deterministic() {
    let graph = arithmetic_graph();
    let mut runtime = ScriptRuntime::new(graph.clone());
    runtime.set("x", ScriptValue::Number(3.0));
    let first = runtime.step().unwrap();
    assert_eq!(first["blackboard"]["result"], 6.0);
    let second = runtime.step().unwrap();
    assert_eq!(second["blackboard"]["result"], 6.0);
    assert_eq!(second["tick"], 2);
    assert_eq!(runtime.trace(), first["trace"].clone());
    let mut replay = ScriptRuntime::new(graph);
    replay.set("x", ScriptValue::Number(3.0));
    replay.step().unwrap();
    replay.step().unwrap();
    assert_eq!(replay.report(), runtime.report());
}

#[test]
fn cycles_and_bad_edges_are_rejected() {
    let mut graph = ScriptGraph::new();
    graph.add_node(ScriptNode::new("a", ScriptNodeKind::Const, [0.0, 0.0]).unwrap()).unwrap();
    graph.add_node(ScriptNode::new("b", ScriptNodeKind::Add, [1.0, 0.0]).unwrap()).unwrap();
    graph.connect("a", "b", "a").unwrap();
    graph.connect("b", "a", "a").unwrap();
    assert!(graph.validate().is_err());
    assert!(graph.connect("missing", "b", "b").is_err());
    let mut runtime = ScriptRuntime::new(graph);
    assert!(runtime.step().is_err());
}

#[test]
fn branch_and_delay_nodes_are_deterministic() {
    let mut graph = ScriptGraph::new();
    let mut condition = ScriptNode::new("cond", ScriptNodeKind::Const, [0.0, 0.0]).unwrap();
    condition.properties.insert("value".to_string(), "true".to_string());
    let mut yes = ScriptNode::new("yes", ScriptNodeKind::Const, [0.0, 60.0]).unwrap();
    yes.properties.insert("value".to_string(), "5".to_string());
    let mut no = ScriptNode::new("no", ScriptNodeKind::Const, [0.0, 120.0]).unwrap();
    no.properties.insert("value".to_string(), "9".to_string());
    let branch = ScriptNode::new("pick", ScriptNodeKind::Branch, [180.0, 60.0]).unwrap();
    let delay = ScriptNode::new("hold", ScriptNodeKind::Delay, [320.0, 60.0]).unwrap();
    let mut output = ScriptNode::new("o", ScriptNodeKind::Output, [460.0, 60.0]).unwrap();
    output.properties.insert("name".to_string(), "chosen".to_string());
    for node in [condition, yes, no, branch, delay, output] { graph.add_node(node).unwrap(); }
    graph.connect("cond", "pick", "condition").unwrap();
    graph.connect("yes", "pick", "true").unwrap();
    graph.connect("no", "pick", "false").unwrap();
    graph.connect("pick", "hold", "value").unwrap();
    graph.connect("hold", "o", "value").unwrap();
    let mut runtime = ScriptRuntime::new(graph);
    assert_eq!(runtime.step().unwrap()["blackboard"]["chosen"], 0.0);
    assert_eq!(runtime.step().unwrap()["blackboard"]["chosen"], 5.0);
    assert_eq!(runtime.step().unwrap()["blackboard"]["chosen"], 5.0);
}

#[test]
fn editor_edits_are_undoable_and_draw_through_widgets() {
    let mut editor = VisualScriptEditor::new(arithmetic_graph());
    editor.add_node("extra", ScriptNodeKind::Const, [500.0, 200.0]).unwrap();
    editor.set_property("extra", "value", "7").unwrap();
    editor.move_node("extra", [520.0, 220.0]).unwrap();
    assert_eq!(editor.graph().nodes.len(), 5);
    editor.undo().unwrap();
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(editor.graph().nodes.len(), 4);
    editor.redo().unwrap();
    assert_eq!(editor.graph().nodes.len(), 5);
    let frame = editor.to_gui_frame(800.0, 600.0).unwrap();
    assert!(frame.widgets.len() >= 5);
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&json!("script-node")));
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&json!("script-link")));
    assert!(k::gui_widgets::pick_gui_widget(&frame, 520.0, 230.0).is_some());
    assert!(editor.to_gui_frame(0.0, 600.0).is_err());
}

#[test]
fn engine_runtime_ticks_visual_script() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    let before = engine.visual_script_report()["tick"].as_u64().unwrap();
    engine.tick(None).unwrap();
    assert!(engine.visual_script_report()["tick"].as_u64().unwrap() > before);
}

#[test]
fn editor_surface_draws_and_picks_script_widgets() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.script_editor.add_node("entry", ScriptNodeKind::Input, [40.0, 40.0]).unwrap();
    surface.rebuild_script_gui(800, 600).unwrap();
    assert!(surface.report()["script_gui"]["widgets"].as_u64().unwrap() >= 1);
    assert!(surface.pick_script_gui(60.0, 50.0).is_some());
    assert!(surface.rebuild_script_gui(0, 600).is_err());
}
#[cfg(feature = "gpu")]
#[test]
fn hardware_script_graph_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let editor = VisualScriptEditor::new(arithmetic_graph());
    let frame = editor.to_gui_frame(64.0, 48.0).unwrap();
    let pixels = device.render_editor_gui(&frame, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&frame, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "visual-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("visual-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "visual-game".to_string() }
}
