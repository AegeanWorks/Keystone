//! Deterministic procedural name generator parity contracts (CPU-only).

use keystone as k;
use k::name_generator::{NameRuntime, NameSettings, NameStyle};

fn settings(seed: u64, min: usize, max: usize, style: NameStyle) -> NameSettings {
    NameSettings::new(seed, min, max, style).unwrap()
}

#[test]
fn settings_round_trip() {
    let s = settings(7, 2, 4, NameStyle::Fantasy);
    assert_eq!(NameSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["seed"], 7);
    assert_eq!(s.report()["min_syllables"], 2);
    assert_eq!(s.report()["max_syllables"], 4);
    assert_eq!(s.report()["style"], "fantasy");
    assert!(NameSettings::new(7, 0, 4, NameStyle::Fantasy).is_err());
    assert!(NameSettings::new(7, 5, 4, NameStyle::Fantasy).is_err());
    assert!(NameSettings::new(7, 2, 9, NameStyle::Fantasy).is_err());
}

#[test]
fn names_are_deterministic() {
    let mut first = NameRuntime::new(settings(7, 2, 4, NameStyle::Fantasy));
    let mut replay = NameRuntime::new(settings(7, 2, 4, NameStyle::Fantasy));
    for _ in 0..10 {
        assert_eq!(first.generate().unwrap(), replay.generate().unwrap());
    }
    assert_eq!(first.names(), replay.names());
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["issued"], 10);
    assert_eq!(first.report()["cached"], 10);
    assert_eq!(first.report()["schema"], 1);
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
    assert_eq!(first.step(1.0 / 60.0).unwrap(), first.report());
}

#[test]
fn engine_exposes_name_generator() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.name_report()["style"], "fantasy");
}

#[test]
fn different_seed_and_style_diverge_but_json_replay_equal() {
    let mut a = NameRuntime::new(settings(7, 2, 4, NameStyle::Fantasy));
    let mut b = NameRuntime::new(settings(8, 2, 4, NameStyle::Fantasy));
    let mut c = NameRuntime::new(settings(7, 2, 4, NameStyle::SciFi));
    for _ in 0..10 {
        a.generate().unwrap();
        b.generate().unwrap();
        c.generate().unwrap();
    }
    assert_ne!(a.names(), b.names());
    assert_ne!(a.names(), c.names());
    assert_ne!(a.to_json(), b.to_json());

    let mut replay = NameRuntime::from_json(&a.to_json()).unwrap();
    assert_eq!(replay.to_json(), a.to_json());
    assert_eq!(replay.names(), a.names());
    assert_eq!(replay.report(), a.report());
    assert_eq!(replay.generate().unwrap(), a.generate().unwrap());
    assert_eq!(replay.to_json(), a.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "names-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("names-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "names-game".to_string() }
}
