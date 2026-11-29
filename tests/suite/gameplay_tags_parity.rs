//! Hierarchical gameplay tag registry and query contracts.

use keystone as k;
use k::gameplay_tags::{GameplayTagQuery, GameplayTagRegistry};
use std::collections::BTreeSet;

fn registry() -> GameplayTagRegistry {
    let mut r = GameplayTagRegistry::new();
    r.register("state").unwrap();
    r.register("state.stunned").unwrap();
    r.register("state.burning").unwrap();
    r.register("damage").unwrap();
    r.register("damage.fire").unwrap();
    r
}

fn tags(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn hierarchy_and_serialization_are_deterministic() {
    let mut r = registry();
    assert_eq!(GameplayTagRegistry::from_json(&r.to_json()).unwrap(), r);
    assert_eq!(r.report()["tags"], 5);
    assert!(r.has("state.stunned"));
    assert!(r.has_parent("state.stunned", "state"));
    assert_eq!(r.children("state"), vec!["state.burning", "state.stunned"]);
    assert!(r.register("state").is_err());
    assert!(r.register("").is_err());
}

#[test]
fn queries_match_parent_requirements_and_exclusions() {
    let r = registry();
    let q = GameplayTagQuery::new(vec!["state".to_string()], vec!["damage.fire".to_string()]).unwrap();
    assert_eq!(GameplayTagQuery::from_json(&q.to_json()).unwrap(), q);
    assert!(q.matches(&r, &tags(&["state.stunned"])));
    assert!(!q.matches(&r, &tags(&["damage.fire"])));
    assert!(!q.matches(&r, &tags(&["state.burning", "damage.fire"])));
    assert!(!GameplayTagQuery::new(vec!["missing".to_string()], vec![])
        .unwrap().matches(&r, &tags(&[])));
}

#[test]
fn engine_exposes_tag_registry() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert!(engine.tag_report()["tags"].as_u64().unwrap() >= 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "tag-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("tag-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "tag-game".to_string() }
}

