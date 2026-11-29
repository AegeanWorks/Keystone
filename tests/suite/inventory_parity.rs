//! Deterministic inventory parity: settings, replay, engine exposure and stacking.

use keystone as k;
use k::inventory::{InventoryRuntime, InventorySettings, ItemDefinition};

fn potion() -> ItemDefinition {
    ItemDefinition {
        id: "potion".to_string(), weight: 1.0, max_stack: 5,
        tags: vec!["consumable".to_string()],
    }
}

fn coin() -> ItemDefinition {
    ItemDefinition {
        id: "coin".to_string(), weight: 0.1, max_stack: 99, tags: Vec::new(),
    }
}

fn replay_runtime() -> InventoryRuntime {
    let mut runtime = InventoryRuntime::new(InventorySettings::new(8, 16, 100.0).unwrap());
    runtime.define(potion()).unwrap();
    runtime.define(coin()).unwrap();
    runtime
}

#[test]
fn settings_serialize_and_validate() {
    let settings = InventorySettings::new(8, 16, 100.0).unwrap();
    let replay = InventorySettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(replay, settings);
    assert_eq!(settings.report()["slots"], 8);
    assert!(InventorySettings::new(0, 16, 100.0).is_err());
}

#[test]
fn inventory_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for runtime in [&mut first, &mut second] {
        runtime.add("potion", 12).unwrap();
        runtime.remove("potion", 4).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.used_slots() > 0);
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_inventory() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.inventory_report()["slots"], 8);
}

#[test]
fn stacking_is_transactional_and_bounded() {
    let mut bounded = InventoryRuntime::new(InventorySettings::new(2, 3, 10.0).unwrap());
    bounded.define(potion()).unwrap();
    bounded.add("potion", 6).unwrap();
    let before = bounded.to_json();
    assert!(bounded.add("potion", 1).is_err());
    assert_eq!(bounded.to_json(), before);
    assert_eq!(bounded.used_slots(), 2);

    let mut runtime = InventoryRuntime::new(InventorySettings::new(3, 4, 10.0).unwrap());
    runtime.define(potion()).unwrap();
    runtime.define(coin()).unwrap();
    runtime.add("potion", 6).unwrap();
    runtime.remove("potion", 2).unwrap();
    runtime.move_slot(1, 0).unwrap();
    assert_eq!(runtime.stacks()[0], Some(k::inventory::ItemStack { id: "potion".into(), count: 4 }));
    assert!(runtime.stacks()[1].is_none());
    runtime.add("potion", 1).unwrap();
    let before_merge = runtime.to_json();
    assert!(runtime.move_slot(1, 0).is_err());
    assert_eq!(runtime.to_json(), before_merge);

    runtime.define(ItemDefinition {
        id: "rock".to_string(), weight: 6.0, max_stack: 2, tags: Vec::new(),
    }).unwrap();
    let before_rock = runtime.to_json();
    assert!(runtime.add("rock", 1).is_err());
    assert_eq!(runtime.to_json(), before_rock);

    runtime.add("coin", 1).unwrap();
    runtime.move_slot(1, 2).unwrap();
    assert_eq!(runtime.stacks()[1].as_ref().unwrap().id, "coin");
    let replay = InventoryRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.stacks(), runtime.stacks());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "inventory-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("inventory-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "inventory-game".to_string() }
}
