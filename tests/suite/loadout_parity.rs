//! Deterministic loadout parity: settings, replay, engine exposure and slot order.

use keystone as k;
use k::loadout::{Loadout, LoadoutRuntime, LoadoutSettings, LoadoutSlot};

fn settings() -> LoadoutSettings {
    LoadoutSettings::new(32, 16).unwrap()
}

fn slot(slot: &str, item: &str, count: u32) -> LoadoutSlot {
    LoadoutSlot { slot: slot.to_string(), item: item.to_string(), count }
}

fn loadout(id: u32, name: &str) -> Loadout {
    Loadout {
        id,
        name: name.to_string(),
        slots: vec![
            slot("main_hand", "sword", 1),
            slot("head", "helm", 1),
            slot("consumable", "potion", 4),
        ],
    }
}

fn replay_runtime() -> LoadoutRuntime {
    let mut runtime = LoadoutRuntime::new(settings());
    runtime.add(loadout(1, "soldier")).unwrap();
    runtime.add(loadout(2, "archer")).unwrap();
    runtime.apply(1).unwrap();
    runtime
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    let replay = LoadoutSettings::from_json(&configured.to_json()).unwrap();
    assert_eq!(replay, configured);
    assert_eq!(replay.max_loadouts, 32);
    assert_eq!(replay.max_slots, 16);
    assert_eq!(configured.report()["max_loadouts"], 32);
    assert_eq!(configured.report()["max_slots"], 16);
    assert!(LoadoutSettings::new(0, 16).is_err());
    assert!(LoadoutSettings::new(32, 0).is_err());
}

#[test]
fn loadout_replays() {
    let mut first = replay_runtime();
    let mut second = replay_runtime();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.active(), Some(1));
    assert_eq!(first.loadouts().len(), 2);
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_loadout() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.loadout_report()["max_loadouts"], 32);
}

#[test]
fn slot_ordering_and_active_clear_stable_with_json_replay() {
    let mut runtime = LoadoutRuntime::new(settings());
    let mut authored = loadout(9, "mage");
    authored.slots = vec![
        slot("staff", "staff", 1),
        slot("head", "hat", 1),
        slot("belt", "rope", 2),
    ];
    runtime.add(authored).unwrap();
    let names = runtime.loadouts()[&9].slots.iter()
        .map(|entry| entry.slot.as_str()).collect::<Vec<_>>();
    assert_eq!(names, vec!["belt", "head", "staff"]);

    runtime.apply(9).unwrap();
    runtime.step(1.0 / 60.0).unwrap();
    assert_eq!(runtime.active(), Some(9));
    runtime.clear().unwrap();
    assert_eq!(runtime.active(), None);

    let before = runtime.to_json();
    let replay = LoadoutRuntime::from_json(&before).unwrap();
    assert_eq!(replay.to_json(), before);
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.loadouts(), runtime.loadouts());
    assert_eq!(replay.active(), runtime.active());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "loadout-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("loadout-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "loadout-game".to_string() }
}
