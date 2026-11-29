//! Parity tests for the deterministic reverse-asset-reference graph.

use keystone as k;
use k::asset_references::{ReferenceRuntime, ReferenceSettings};
use serde_json::json;

fn settings() -> ReferenceSettings {
    ReferenceSettings::new(16, vec!["root".to_string()], true).unwrap()
}

fn graph(runtime: &mut ReferenceRuntime) {
    runtime.register("root".to_string(), vec!["a".to_string(), "b".to_string()]).unwrap();
    runtime.register("a".to_string(), vec!["c".to_string()]).unwrap();
    runtime.register("b".to_string(), vec!["c".to_string()]).unwrap();
    runtime.register("c".to_string(), Vec::new()).unwrap();
}

#[test]
fn settings_serialize_and_validate() {
    let original = ReferenceSettings::new(16, vec!["root".to_string()], true).unwrap();
    let decoded = ReferenceSettings::from_json(&original.to_json()).unwrap();
    assert_eq!(decoded, original);
    assert_eq!(decoded.report()["max_depth"], 16);
    assert!(ReferenceSettings::new(0, vec!["root".to_string()], true).is_err());
    assert!(ReferenceSettings::new(16, vec!["  ".to_string()], true).is_err());
}

#[test]
fn asset_references_replay() {
    let mut left = ReferenceRuntime::new(settings());
    let mut right = ReferenceRuntime::new(settings());
    graph(&mut left);
    graph(&mut right);
    for _ in 0..3 {
        let a = left.step(1.0 / 60.0).unwrap();
        let b = right.step(1.0 / 60.0).unwrap();
        assert_eq!(a, b);
    }
    assert_eq!(left.report(), right.report());
    assert_eq!(left.report()["tick"], 3);
    assert_eq!(left.find_references("c"), vec!["a".to_string(), "b".to_string()]);
    assert!(left.orphans().is_empty());
    assert!(left.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_asset_references() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.asset_references_report()["max_depth"], 16);
}

#[test]
fn reverse_graph_and_delete_plan() {
    let mut runtime = ReferenceRuntime::new(settings());
    graph(&mut runtime);
    for (from, to) in [("root", "a"), ("root", "b"), ("a", "c"), ("b", "c")] {
        assert!(runtime.find_references(to).contains(&from.to_string()),
                "edge {}->{} must be mirrored in the reverse index", from, to);
    }

    let plan = runtime.delete_plan("c");
    assert_eq!(plan["blockers"], json!(["a", "b"]));
    assert_eq!(plan["deletable"], false);

    let replay = ReferenceRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.find_references("c"), vec!["a".to_string(), "b".to_string()]);

    runtime.unregister("c").unwrap();
    assert!(runtime.find_references("c").is_empty());
    let after = ReferenceRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(after.find_references("c"), runtime.find_references("c"));
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "asset-refs-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("asset-refs-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "asset-refs-game".to_string() }
}
