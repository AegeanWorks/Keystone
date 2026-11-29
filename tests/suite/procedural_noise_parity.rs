//! Deterministic CPU-only procedural noise contracts.

use keystone as k;
use k::procedural_noise::{NoiseKind, NoiseRuntime, NoiseSettings};

fn settings() -> NoiseSettings {
    NoiseSettings::new(32, 24, 2.0, 0xC0FFEE, 4, NoiseKind::Value).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(NoiseSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["octaves"], 4);
    assert!(NoiseSettings::new(32, 24, 2.0, 7, 0, NoiseKind::Value).is_err());
    assert!(NoiseSettings::new(32, 24, 2.0, 7, 9, NoiseKind::Value).is_err());
    assert!(NoiseSettings::new(0, 24, 2.0, 7, 4, NoiseKind::Value).is_err());
}

#[test]
fn noise_field_replays() {
    let mut first = NoiseRuntime::new(settings()).unwrap();
    let mut replay = NoiseRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), replay.step().unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.field().len(), 32 * 24);
    assert!(first.field().iter().all(|v| v.is_finite() && *v >= -1.0 && *v <= 1.0));
}

#[test]
fn seed_and_frequency_change_output() {
    let mut base = NoiseRuntime::new(settings()).unwrap();
    let mut other_seed = NoiseRuntime::new(
        NoiseSettings::new(32, 24, 2.0, 0xC0FF01, 4, NoiseKind::Value).unwrap(),
    ).unwrap();
    let mut other_frequency = NoiseRuntime::new(
        NoiseSettings::new(32, 24, 3.0, 0xC0FFEE, 4, NoiseKind::Value).unwrap(),
    ).unwrap();
    base.step().unwrap();
    other_seed.step().unwrap();
    other_frequency.step().unwrap();
    assert_ne!(base.field(), other_seed.field());
    assert_ne!(base.field(), other_frequency.field());

    let mut replay = NoiseRuntime::from_json(&other_seed.to_json()).unwrap();
    assert_eq!(replay.to_json(), other_seed.to_json());
    assert_eq!(replay.step().unwrap(), other_seed.step().unwrap());
}

#[test]
fn engine_exposes_procedural_noise() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.noise_report()["width"], 32);
}


#[test]
fn settings_reject_huge_frequency() {
    assert!(NoiseSettings::new(4, 4, 1e12, 7, 2, NoiseKind::Value).is_err());
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "noise-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("noise-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "noise-game".to_string() }
}
