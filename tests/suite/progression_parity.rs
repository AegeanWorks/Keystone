//! Deterministic progression/XP parity contracts (CPU-only).

use keystone as k;
use k::progression::{ProgressionRuntime, ProgressionSettings};

fn settings() -> ProgressionSettings {
    ProgressionSettings::new(16, 100, 2, 50, 1).unwrap()
}

#[test]
fn settings_round_trip() {
    let settings = settings();
    assert_eq!(ProgressionSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(settings.report()["max_level"], 50);
    assert!(ProgressionSettings::new(16, 100, 0, 50, 1).is_err());
}

#[test]
fn progression_replays() {
    let mut first = ProgressionRuntime::new(settings());
    let mut second = ProgressionRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.create("hero".to_string()).unwrap();
        runtime.grant_xp("hero", 700).unwrap();
        runtime.spend_point("hero", "vitality").unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.tracks()["hero"].level, 4);
    assert_eq!(first.events().len(), 3);
}

#[test]
fn engine_exposes_progression() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.progression_report()["max_tracks"], 16);
}

#[test]
fn thresholds_and_levelups_are_stable() {
    let mut runtime = ProgressionRuntime::new(settings());
    let mut stepwise = ProgressionRuntime::new(settings());
    runtime.create("hero".to_string()).unwrap();
    stepwise.create("hero".to_string()).unwrap();
    assert_eq!(runtime.threshold(1).unwrap(), 0);
    assert_eq!(runtime.threshold(2).unwrap(), 100);
    assert_eq!(runtime.threshold(3).unwrap(), 300);
    assert_eq!(runtime.threshold(4).unwrap(), 700);

    runtime.grant_xp("hero", 700).unwrap();
    for _ in 0..7 {
        stepwise.grant_xp("hero", 100).unwrap();
    }
    assert_eq!(runtime.tracks()["hero"], stepwise.tracks()["hero"]);
    assert_eq!(runtime.events(), stepwise.events());
    assert_eq!(runtime.report(), stepwise.report());

    runtime.spend_point("hero", "vitality").unwrap();
    runtime.spend_point("hero", "strength").unwrap();
    assert_eq!(ProgressionRuntime::available_points(
        &runtime.tracks()["hero"], runtime.settings()), 1);
    runtime.spend_point("hero", "vitality").unwrap();
    assert!(runtime.spend_point("hero", "vitality").is_err());

    runtime.grant_xp("hero", u64::MAX / 2).unwrap();
    assert_eq!(runtime.tracks()["hero"].level, 50);
    let events_at_cap = runtime.events().len();
    assert_eq!(events_at_cap, 49);
    runtime.grant_xp("hero", 1_000).unwrap();
    assert_eq!(runtime.tracks()["hero"].level, 50);
    assert_eq!(runtime.events().len(), events_at_cap);
    assert_eq!(ProgressionRuntime::from_json(&runtime.to_json()).unwrap(), runtime);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "progression-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("progression-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "progression-game".to_string() }
}
