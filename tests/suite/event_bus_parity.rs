//! Deterministic gameplay event bus contracts.

use keystone as k;
use k::event_bus::{EventBus, GameEvent};
use serde_json::json;

fn bus() -> EventBus {
    let mut bus = EventBus::new();
    bus.subscribe("ui", "damage").unwrap();
    bus.subscribe("audio", "damage").unwrap();
    bus.subscribe("ai", "alert").unwrap();
    bus
}

#[test]
fn events_serialize_and_deliver_in_order() {
    let mut bus = bus();
    assert_eq!(EventBus::from_json(&bus.to_json()).unwrap(), bus);
    bus.emit("damage", json!({"amount": 5})).unwrap();
    bus.emit("alert", json!({"source": "enemy"})).unwrap();
    let log = bus.log();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].kind, "damage");
    assert_eq!(log[0].subscribers, vec!["audio", "ui"]);
    assert_eq!(log[1].subscribers, vec!["ai"]);
    assert_eq!(GameEvent::from_json(&log[0].to_json()).unwrap(), log[0]);
}

#[test]
fn fixed_step_replay_is_deterministic() {
    let mut first = bus();
    let mut replay = EventBus::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        first.step(1.0 / 60.0).unwrap();
        replay.step(1.0 / 60.0).unwrap();
    }
    first.emit("damage", json!({"amount": 1})).unwrap();
    replay.emit("damage", json!({"amount": 1})).unwrap();
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.step(0.0).is_err());
    assert!(first.subscribe("", "damage").is_err());
    assert!(first.emit("unknown", json!({})).is_err());
    assert!(first.drain(99).is_empty());
}

#[test]
fn engine_exposes_event_bus() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.event_report()["events"], 0);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "event-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("event-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "event-game".to_string() }
}
