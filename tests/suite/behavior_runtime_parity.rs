//! Fixed-step behavior runtime and editor graph contracts.

use keystone as k;
use k::behavior_tree::{BehaviorNode, BehaviorStatus, BehaviorTree};
use k::behavior_runtime::{BehaviorEditor, BehaviorRuntime};

fn tree() -> BehaviorTree {
    BehaviorTree::new(BehaviorNode::Selector(vec![
        BehaviorNode::Sequence(vec![
            BehaviorNode::Condition("alert".to_string()),
            BehaviorNode::Action("attack".to_string()),
        ]),
        BehaviorNode::Action("patrol".to_string()),
    ]))
}

#[test]
fn runtime_serializes_and_replays() {
    let mut first = BehaviorRuntime::new(tree());
    first.set_fact("alert", true);
    let one = first.step(1.0 / 60.0).unwrap();
    assert_eq!(one["status"], "success");
    assert_eq!(one["actions"][0], "attack");
    let mut replay = BehaviorRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replay.report(), first.report());
    assert_eq!(replay.step(1.0 / 60.0).unwrap(), first.step(1.0 / 60.0).unwrap());
    first.set_fact("alert", false);
    assert_eq!(first.step(1.0 / 60.0).unwrap()["actions"][0], "patrol");
    assert!(first.step(0.0).is_err());
}

#[test]
fn behavior_tree_json_still_round_trips() {
    let original = tree();
    assert_eq!(BehaviorTree::from_json(&original.to_json()).unwrap(), original);
    assert_eq!(BehaviorStatus::Success.as_str(), "success");
}

#[test]
fn editor_edits_undo_and_draw_widgets() {
    let mut editor = BehaviorEditor::new(tree());
    editor.append_action("retreat").unwrap();
    editor.append_condition("tired").unwrap();
    assert_eq!(editor.report()["nodes"], 7);
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(editor.report()["nodes"], 5);
    editor.redo().unwrap();
    editor.redo().unwrap();
    assert_eq!(editor.report()["nodes"], 7);
    let frame = editor.to_gui_frame(800.0, 600.0).unwrap();
    assert!(frame.widgets.len() >= 4);
    assert!(frame.report()["kinds"].as_array().unwrap().contains(&serde_json::json!("script-node")));
    assert!(k::gui_widgets::pick_gui_widget(&frame, 20.0, 20.0).is_some());
    assert!(editor.to_gui_frame(0.0, 600.0).is_err());
}

#[test]
fn editor_surface_wires_behavior_graph() {
    let mut surface = k::window_surface::EditorSurface::default();
    surface.behavior_editor.append_action("wave").unwrap();
    surface.rebuild_behavior_gui(800, 600).unwrap();
    assert!(surface.report()["behavior_gui"]["widgets"].as_u64().unwrap() > 0);
    assert!(surface.pick_behavior_gui(20.0, 20.0).is_some());
}

#[test]
fn engine_exposes_behavior_runtime() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.behavior_report()["tick"], 0);
    engine.tick(None).unwrap();
    assert_eq!(engine.behavior_report()["tick"], 1);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_behavior_graph_renders_through_gui_overlay() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let editor = BehaviorEditor::new(tree());
    let frame = editor.to_gui_frame(64.0, 48.0).unwrap();
    let pixels = device.render_editor_gui(&frame, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_editor_gui(&frame, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "behavior-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("behavior-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "behavior-game".to_string() }
}

