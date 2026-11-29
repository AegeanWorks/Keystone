//! Versioned save-game slot and migration contracts.

use keystone as k;
use k::save_game::{SaveSlot, SaveStore, SAVE_SCHEMA_VERSION};
use serde_json::json;

#[test]
fn slots_round_trip_and_detect_corruption() {
    let mut store = SaveStore::new();
    let slot = store.write(1, "Act 1", json!({"tick": 12, "health": 80})).unwrap();
    assert_eq!(slot.schema, SAVE_SCHEMA_VERSION);
    assert!(!slot.checksum.is_empty());
    assert!(slot.verify().is_ok());
    assert_eq!(store.read(1).unwrap(), slot);
    assert_eq!(store.report()["slots"], 1);
    let mut corrupt = slot.clone();
    corrupt.payload = json!({"tick": 13, "health": 80});
    assert!(corrupt.verify().is_err());
    assert!(store.read(99).is_err());
}

#[test]
fn old_slots_migrate_to_current_schema() {
    let mut store = SaveStore::new();
    let old = SaveSlot::new(2, "Legacy", 1, json!({"tick": 5})).unwrap();
    store.insert(old).unwrap();
    let migrated = store.read(2).unwrap();
    assert_eq!(migrated.schema, SAVE_SCHEMA_VERSION);
    assert_eq!(migrated.payload["version"], 1);
    assert!(migrated.verify().is_ok());
    assert!(SaveStore::from_json(&store.to_json()).unwrap().read(2).unwrap().verify().is_ok());
}

#[test]
fn stores_replay_deterministically() {
    let mut first = SaveStore::new();
    let mut replay = SaveStore::new();
    for index in 1..=3 {
        let payload = json!({"tick": index, "label": format!("slot-{index}")});
        first.write(index, &format!("Slot {index}"), payload.clone()).unwrap();
        replay.write(index, &format!("Slot {index}"), payload).unwrap();
    }
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.list(), vec![1, 2, 3]);
    first.delete(2).unwrap();
    assert_eq!(first.list(), vec![1, 3]);
    assert!(first.delete(2).is_err());
}

#[test]
fn engine_exposes_save_store() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.save_report()["slots"], 0);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "save-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("save-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "save-game".to_string() }
}

