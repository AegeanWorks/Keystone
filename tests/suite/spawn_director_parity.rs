//! Deterministic spawn director contracts.

use keystone as k;
use k::spawn_director::{SpawnRuntime, SpawnSettings, SpawnRule};

fn settings(seed: u64) -> SpawnSettings {
    SpawnSettings::new(seed, 4, 32).unwrap()
}

fn rule(id: u32, weight: u32, interval: u64) -> SpawnRule {
    SpawnRule {
        id,
        prefab: "orc".to_string(),
        weight,
        interval_ticks: interval,
        max_alive: 1024,
    }
}

#[test]
fn settings_round_trip_and_validation() {
    let s = settings(17);
    assert_eq!(SpawnSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["capacity"], 32);
    assert!(SpawnSettings::new(17, 1, 0).is_err());
}

#[test]
fn spawn_replays() {
    let mut first = SpawnRuntime::new(settings(17));
    let mut replay = SpawnRuntime::new(settings(17));
    first.add_rule(SpawnRule {
        id: 1,
        prefab: "orc".to_string(),
        weight: 1,
        interval_ticks: 2,
        max_alive: 4,
    }).unwrap();
    replay.add_rule(SpawnRule {
        id: 1,
        prefab: "orc".to_string(),
        weight: 1,
        interval_ticks: 2,
        max_alive: 4,
    }).unwrap();
    for _ in 0..8 {
        first.step().unwrap();
        replay.step().unwrap();
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert!(!first.events().is_empty());
    assert!(first.despawn(1).unwrap());
    assert_eq!(SpawnRuntime::from_json(&first.to_json()).unwrap(), first);
}

#[test]
fn engine_exposes_spawn_director() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.spawn_report()["capacity"], 32);
}

#[test]
fn deterministic_rolls_and_capacity() {
    let mut a = SpawnRuntime::new(settings(7));
    let mut b = SpawnRuntime::new(settings(7));
    let mut c = SpawnRuntime::new(settings(8));
    for runtime in [&mut a, &mut b, &mut c] {
        runtime.add_rule(rule(1, 2, 1)).unwrap();
    }
    for _ in 0..128 {
        a.step().unwrap();
        b.step().unwrap();
        c.step().unwrap();
    }
    assert!(!a.events().is_empty());
    assert_eq!(a.events(), b.events());
    assert_ne!(a.events(), c.events());
    assert!(a.events().len() <= 32);
    assert_eq!(a.report()["capacity"], 32);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "spawn-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("spawn-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "spawn-game".to_string() }
}
