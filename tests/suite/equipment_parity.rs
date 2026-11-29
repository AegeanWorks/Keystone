//! Deterministic equipment parity: settings, replay, engine exposure and replacement.

use keystone as k;
use k::equipment::{EquipItem, EquipSlot, EquipmentRuntime, EquipmentSettings};

fn all_slots() -> Vec<EquipSlot> {
    vec![
        EquipSlot::Head, EquipSlot::Chest, EquipSlot::Hands,
        EquipSlot::Feet, EquipSlot::MainHand, EquipSlot::OffHand,
    ]
}

fn settings() -> EquipmentSettings {
    EquipmentSettings::new(all_slots(), 100.0).unwrap()
}

fn item(id: &str, slot: EquipSlot, power: f64) -> EquipItem {
    EquipItem { id: id.to_string(), slot, power }
}

fn replay_runtime() -> EquipmentRuntime {
    let mut runtime = EquipmentRuntime::new(settings());
    runtime.equip(item("helm", EquipSlot::Head, 5.0)).unwrap();
    runtime.equip(item("armor", EquipSlot::Chest, 12.0)).unwrap();
    runtime.equip(item("sword", EquipSlot::MainHand, 20.0)).unwrap();
    runtime
}

#[test]
fn settings_round_trip() {
    let settings = settings();
    let replay = EquipmentSettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(replay, settings);
    assert_eq!(replay.slots, all_slots());
    assert_eq!(settings.report()["slots"], 6);
    assert!(EquipmentSettings::new(Vec::new(), 100.0).is_err());
}

#[test]
fn equipment_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.total_power() > 0.0);
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_equipment() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.equipment_report()["slots"], 6);
}

#[test]
fn replacement_and_json_replay() {
    let mut runtime = EquipmentRuntime::new(settings());
    assert!(runtime.equip(item("helm", EquipSlot::Head, 5.0)).unwrap().is_none());
    let old = runtime.equip(item("great_helm", EquipSlot::Head, 9.0)).unwrap().unwrap();
    assert_eq!(old.id, "helm");
    assert_eq!(runtime.total_power(), 9.0);
    assert_eq!(runtime.equipped().len(), 1);

    let removed = runtime.unequip(EquipSlot::Head).unwrap().unwrap();
    assert_eq!(removed.id, "great_helm");
    assert_eq!(runtime.total_power(), 0.0);

    runtime.equip(item("great_helm", EquipSlot::Head, 9.0)).unwrap();
    runtime.equip(item("sword", EquipSlot::MainHand, 20.0)).unwrap();
    runtime.step(1.0 / 60.0).unwrap();
    let replay = EquipmentRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.equipped(), runtime.equipped());
    assert_eq!(replay.total_power(), runtime.total_power());
    assert_eq!(replay.report(), runtime.report());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "equipment-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("equipment-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "equipment-game".to_string() }
}
