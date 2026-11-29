//! Deterministic, CPU-only dialogue-tree parity contracts.

use keystone as k;
use k::dialogue_tree::{DialogueNode, DialogueRuntime, DialogueSettings};

fn settings() -> DialogueSettings { DialogueSettings::new(64, 32).unwrap() }

fn leaf(id: u32, speaker: &str, text: &str) -> DialogueNode {
    DialogueNode {
        id,
        speaker: speaker.to_string(),
        text: text.to_string(),
        choices: Vec::new(),
    }
}

fn greeting() -> DialogueNode {
    DialogueNode {
        id: 1,
        speaker: "narrator".to_string(),
        text: "The gate creaks open.".to_string(),
        choices: vec![("enter".to_string(), 2)],
    }
}

fn simple_runtime() -> DialogueRuntime {
    let mut runtime = DialogueRuntime::new(settings());
    // The terminal node is authored first so the choice target already exists.
    runtime.add_node(leaf(2, "guard", "Halt.")).unwrap();
    runtime.add_node(greeting()).unwrap();
    runtime
}

fn branching_runtime(reverse: bool) -> DialogueRuntime {
    let leaves = [leaf(2, "guard", "Halt."), leaf(3, "sage", "Welcome.")];
    let mut runtime = DialogueRuntime::new(settings());
    if reverse {
        runtime.add_node(leaves[1].clone()).unwrap();
        runtime.add_node(leaves[0].clone()).unwrap();
    } else {
        runtime.add_node(leaves[0].clone()).unwrap();
        runtime.add_node(leaves[1].clone()).unwrap();
    }
    runtime.add_node(DialogueNode {
        id: 1,
        speaker: "narrator".to_string(),
        text: "Choose a path.".to_string(),
        choices: vec![
            ("ask".to_string(), 2),
            ("leave".to_string(), 3),
            ("end".to_string(), 0),
        ],
    }).unwrap();
    runtime
}

#[test]
fn dialogue_settings_round_trip() {
    let settings = settings();
    assert_eq!(settings.report()["max_nodes"], 64);
    assert_eq!(settings.report()["max_history"], 32);
    assert_eq!(DialogueSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(DialogueSettings::new(0, 32).is_err());
    assert!(DialogueSettings::new(64, 0).is_err());
}

#[test]
fn dialogue_replays() {
    let mut first = simple_runtime();
    let mut second = simple_runtime();
    for runtime in [&mut first, &mut second] {
        runtime.begin(1).unwrap();
        runtime.choose(0).unwrap();
    }
    assert_eq!(first.history().len(), 2);
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(DialogueRuntime::from_json(&first.to_json()).unwrap().report(), first.report());
}

#[test]
fn engine_exposes_dialogue_tree() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.dialogue_report()["max_nodes"], 64);
}

#[test]
fn choices_and_replay_are_stable() {
    let mut forward = branching_runtime(false);
    let mut reversed = branching_runtime(true);
    forward.begin(1).unwrap();
    reversed.begin(1).unwrap();
    assert!(forward.choose(99).is_err());
    forward.choose(0).unwrap();
    reversed.choose(0).unwrap();
    assert_eq!(forward.history(), reversed.history());
    assert_eq!(forward.current(), Some(2));

    let replay = DialogueRuntime::from_json(&forward.to_json()).unwrap();
    assert_eq!(replay.report(), forward.report());
    assert_eq!(replay.history(), forward.history());

    forward.begin(1).unwrap();
    forward.choose(2).unwrap(); // target 0 ends the conversation
    assert_eq!(forward.current(), None);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "dialogue-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("dialogue-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "dialogue-game".to_string() }
}
