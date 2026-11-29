//! Deterministic CPU-only animation montage composite contracts and engine exposure.

use keystone as k;
use k::animation_montage::{MontageNotify, MontageRuntime, MontageSection, MontageSettings};
use serde_json::json;

fn settings() -> MontageSettings {
    MontageSettings::new(8, 16, 0.1).unwrap()
}

fn runtime() -> MontageRuntime {
    let mut runtime = MontageRuntime::new(settings());
    runtime.add_section(MontageSection {
        name: "idle".to_string(),
        clip: "idle_clip".to_string(),
        start_s: 0.0,
        end_s: 1.0,
        slot: 0,
    }).unwrap();
    runtime
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    let encoded = configured.to_json();
    assert_eq!(MontageSettings::from_json(&encoded).unwrap(), configured);
    assert_eq!(configured.report()["max_sections"], 8);
    assert_eq!(configured.report()["max_notifies"], 16);
    assert_eq!(configured.report()["blend_seconds"], 0.1);
    assert_eq!(encoded["max_sections"], 8);
    assert!(MontageSettings::new(0, 16, 0.1).is_err());
    assert!(MontageSettings::new(8, 0, 0.1).is_err());
    assert!(MontageSettings::new(8, 16, -0.1).is_err());
    assert!(MontageSettings::new(8, 16, f64::NAN).is_err());
}

#[test]
fn montage_replays() {
    let mut first = runtime();
    let mut second = runtime();
    for instance in [&mut first, &mut second] {
        instance.add_notify(MontageNotify { name: "hit".to_string(), time_s: 0.5 }).unwrap();
        instance.play().unwrap();
    }
    for _ in 0..3 {
        let left = first.step(1.0 / 60.0).unwrap();
        let right = second.step(1.0 / 60.0).unwrap();
        assert_eq!(left, right);
    }
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(MontageRuntime::from_json(&first.to_json()).unwrap(), first);
    assert!(first.step(0.0).is_err());
    assert!(first.step(-1.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_animation_montage() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.montage_report()["max_sections"], 8);
}

#[test]
fn notifies_fire_in_order_and_replay_holds() {
    fn play(insertion: &[(&str, f64)]) -> MontageRuntime {
        let mut instance = runtime();
        for (name, time_s) in insertion {
            instance.add_notify(MontageNotify {
                name: (*name).to_string(), time_s: *time_s,
            }).unwrap();
        }
        instance.play().unwrap();
        for _ in 0..30 {
            instance.step(1.0 / 60.0).unwrap();
        }
        instance
    }

    let reversed = play(&[("c", 0.3), ("b", 0.2), ("a", 0.1)]);
    let forward = play(&[("a", 0.1), ("b", 0.2), ("c", 0.3)]);
    let expected = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    assert_eq!(reversed.fired(), expected.as_slice());
    assert_eq!(forward.fired(), reversed.fired());
    assert_eq!(forward.fired().iter().filter(|name| *name == "a").count(), 1);
    assert_eq!(reversed.report()["fired"], json!(["a", "b", "c"]));

    let replayed = MontageRuntime::from_json(&reversed.to_json()).unwrap();
    assert_eq!(replayed.fired(), reversed.fired());
    assert_eq!(replayed.report(), reversed.report());
    assert_eq!(replayed.notifies(), reversed.notifies());
    assert_eq!(replayed.sections(), reversed.sections());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "montage-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("montage-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({ "axes": [] }) }
    fn status(&self) -> String { "montage-game".to_string() }
}
