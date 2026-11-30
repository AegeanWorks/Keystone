//! Deterministic harvestable resource node parity contracts.

use keystone as k;
use k::resource_node::{NodeRuntime, NodeSettings, ResourceNode};

fn node(id: u32, kind: &str, amount: u32, capacity: u32, regen: f64) -> ResourceNode {
    ResourceNode { id, kind: kind.to_string(), amount, capacity, regen }
}

#[test]
fn settings_round_trip() {
    let settings = NodeSettings::new(32, 64).unwrap();
    assert_eq!(settings.report()["max_nodes"], 32);
    assert_eq!(settings.report()["max_events"], 64);
    assert_eq!(NodeSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(NodeSettings::new(0, 1).is_err());
    assert!(NodeSettings::new(1, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = NodeRuntime::new(NodeSettings::new(4, 8).unwrap());
    let mut second = NodeRuntime::new(NodeSettings::new(4, 8).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.add(node(1, "ore", 10, 20, 2.0)).unwrap();
        runtime.add(node(2, "wood", 5, 20, 1.5)).unwrap();
        assert_eq!(runtime.harvest(1, 3).unwrap(), 3);
        assert_eq!(runtime.harvest(2, 99).unwrap(), 5);
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_resource_node() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.nodes_report()["max_nodes"], 32);
    engine.tick(None).unwrap();
    assert_eq!(engine.nodes_report()["max_nodes"], 32);
}

#[test]
fn regen_is_bounded_and_json_replays() {
    let mut runtime = NodeRuntime::new(NodeSettings::new(4, 8).unwrap());
    runtime.add(node(1, "crystal", 1, 4, 10.0)).unwrap();
    assert!(runtime.step(f64::NAN).is_err());
    assert!(runtime.step(0.0).is_err());
    assert_eq!(runtime.report()["tick"], 0);
    for _ in 0..10 {
        runtime.step(1.0).unwrap();
    }
    assert_eq!(runtime.nodes()[&1].amount, 4);
    assert_eq!(runtime.harvest(1, 100).unwrap(), 4);
    assert_eq!(runtime.nodes()[&1].amount, 0);

    let mut replay = NodeRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.nodes(), runtime.nodes());
    assert_eq!(replay.events(), runtime.events());
    replay.step(1.0).unwrap();
    runtime.step(1.0).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "nodes-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("nodes-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "nodes-game".to_string() }
}
