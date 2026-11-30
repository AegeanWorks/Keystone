//! Deterministic skill tree parity: settings, replay, engine exposure and parent gating.

use keystone as k;
use k::skill_tree::{SkillNode, SkillRuntime, SkillSettings};

fn settings() -> SkillSettings {
    SkillSettings::new(16, 20).unwrap()
}

fn node(id: u32, name: &str, parent: Option<u32>, cost: u32, max_rank: u32) -> SkillNode {
    SkillNode {
        id,
        name: name.to_string(),
        parent,
        cost,
        max_rank,
    }
}

fn replay_runtime() -> SkillRuntime {
    let mut runtime = SkillRuntime::new(settings());
    runtime.add_node(node(1, "root", None, 2, 2)).unwrap();
    runtime.add_node(node(2, "child", Some(1), 3, 1)).unwrap();
    runtime.add_node(node(3, "sibling", None, 4, 1)).unwrap();
    runtime.spend(1).unwrap();
    runtime
}

#[test]
fn settings_round_trip() {
    let settings = settings();
    let replay = SkillSettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(replay, settings);
    assert_eq!(settings.report()["max_nodes"], 16);
    assert_eq!(settings.report()["max_points"], 20);
    assert!(SkillSettings::new(0, 20).is_err());
    assert!(SkillSettings::new(16, 0).is_err());
}

#[test]
fn skill_tree_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for runtime in [&mut first, &mut second] {
        assert!(runtime.spend(1).unwrap());
        assert!(runtime.spend(2).unwrap());
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.nodes().len(), 3);
    assert_eq!(first.ranks()[&1], 2);
    assert_eq!(first.ranks()[&2], 1);
    assert_eq!(first.points(), 13);
}

#[test]
fn engine_exposes_skill_tree() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.skills_report()["max_nodes"], 16);
}

#[test]
fn parent_gating_and_refund_are_stable() {
    let mut runtime = SkillRuntime::new(settings());
    runtime.add_node(node(1, "root", None, 2, 1)).unwrap();
    runtime.add_node(node(2, "child", Some(1), 3, 1)).unwrap();

    assert!(!runtime.spend(2).unwrap());
    assert!(runtime.spend(1).unwrap());
    assert!(runtime.spend(2).unwrap());
    assert!(!runtime.refund(1).unwrap());
    assert!(runtime.refund(2).unwrap());
    assert!(runtime.refund(1).unwrap());
    assert!(!runtime.refund(1).unwrap());

    assert!(runtime.add_node(node(2, "duplicate", None, 1, 1)).is_err());
    assert!(runtime.add_node(node(3, "", None, 1, 1)).is_err());
    assert!(runtime.add_node(node(3, "free", None, 0, 1)).is_err());
    assert!(runtime.add_node(node(3, "capped", None, 1, 0)).is_err());
    assert!(runtime.add_node(node(3, "orphan", Some(99), 1, 1)).is_err());
    assert!(runtime.spend(99).is_err());
    assert!(runtime.refund(99).is_err());
    assert!(runtime.step(f64::NAN).is_err());
    assert!(runtime.step(f64::INFINITY).is_err());
    assert!(runtime.step(0.0).is_err());

    runtime.step(1.0 / 60.0).unwrap();
    let replay = SkillRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay, runtime);
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.ranks(), runtime.ranks());
    assert_eq!(replay.points(), runtime.points());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "skills-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("skills-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "skills-game".to_string() }
}
