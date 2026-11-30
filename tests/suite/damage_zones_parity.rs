//! Deterministic damage-volume accumulation contracts (CPU-only, no GPU path).

use keystone as k;
use k::damage_zones::{DamageRuntime, DamageSettings, DamageZone};
use serde_json::{json, Value};

fn settings() -> DamageSettings { DamageSettings::new(16, 0.25, 64).unwrap() }

fn add_zones(runtime: &mut DamageRuntime) {
    runtime.add(DamageZone {
        id: 1, x: 0.0, y: 0.0, z: 0.0, radius: 5.0, dps: 8.0,
    }).unwrap();
    runtime.add(DamageZone {
        id: 2, x: 2.0, y: 0.0, z: 0.0, radius: 2.0, dps: 4.0,
    }).unwrap();
}

#[test]
fn settings_round_trip() {
    let s = settings();
    assert_eq!(DamageSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.to_json()["max_zones"], 16);
    assert_eq!(s.to_json()["resistance"], 0.25);
    assert_eq!(s.report()["max_zones"], 16);
    assert_eq!(s.report()["resistance"], 0.25);
    assert!(DamageSettings::new(16, f64::NAN, 64).is_err());
    assert!(DamageSettings::new(0, 0.25, 64).is_err());
    assert!(DamageSettings::new(16, 0.25, 0).is_err());
}

#[test]
fn two_runtimes_replay() {
    let mut first = DamageRuntime::new(settings()).unwrap();
    let mut replay = DamageRuntime::new(settings()).unwrap();
    add_zones(&mut first);
    add_zones(&mut replay);

    for _ in 0..3 {
        let applied = first.sample(9, 0.0, 0.0, 0.0, 0.25).unwrap();
        assert_eq!(replay.sample(9, 0.0, 0.0, 0.0, 0.25).unwrap(), applied);
        let expected = first.step(0.25).unwrap();
        assert_eq!(replay.step(0.25).unwrap(), expected);
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.to_json(), replay.to_json());
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.step(-1.0).is_err());
}

#[test]
fn engine_exposes_damage_zones() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.damage_report()["max_zones"], 16);
}

#[test]
fn resistance_reduces_damage_and_replay_equal() {
    let mut open = DamageRuntime::new(DamageSettings::new(16, 0.0, 64).unwrap()).unwrap();
    let mut resistant = DamageRuntime::new(settings()).unwrap();
    for runtime in [&mut open, &mut resistant] {
        runtime.add(DamageZone {
            id: 5, x: 1.0, y: 2.0, z: 3.0, radius: 2.0, dps: 10.0,
        }).unwrap();
    }
    let raw = open.sample(3, 1.0, 2.0, 3.0, 1.0).unwrap();
    let mitigated = resistant.sample(3, 1.0, 2.0, 3.0, 1.0).unwrap();
    assert_eq!(raw, 10.0);
    assert_eq!(mitigated, 7.5);
    assert!(mitigated < raw);
    assert_eq!(open.accum()[&3], 10.0);
    assert_eq!(resistant.accum()[&3], 7.5);

    // A strict JSON round-trip continues identically.
    let mut replay = DamageRuntime::from_json(&resistant.to_json()).unwrap();
    assert_eq!(replay.to_json(), resistant.to_json());
    for _ in 0..3 {
        let applied = resistant.sample(3, 1.0, 2.0, 3.0, 0.5).unwrap();
        assert_eq!(replay.sample(3, 1.0, 2.0, 3.0, 0.5).unwrap(), applied);
        assert_eq!(replay.step(0.5).unwrap(), resistant.step(0.5).unwrap());
    }
    assert_eq!(replay.report(), resistant.report());
    assert_eq!(replay.to_json(), resistant.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "damage-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("damage-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> Value { json!({}) }
    fn actions(&self) -> Value { json!({ "axes": [] }) }
    fn status(&self) -> String { "damage-game".to_string() }
}
