//! Deterministic achievement tracker parity contracts (CPU-only).

use keystone as k;
use k::achievement_tracker::{AchievementDefinition, AchievementRuntime, AchievementSettings};

fn settings() -> AchievementSettings {
    AchievementSettings::new(32, 64).unwrap()
}

fn definition(id: &str, counter: &str, threshold: u64) -> AchievementDefinition {
    AchievementDefinition {
        id: id.to_string(),
        counter: counter.to_string(),
        threshold,
        name: format!("Achievement {id}"),
    }
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    assert_eq!(
        AchievementSettings::from_json(&configured.to_json()).unwrap(),
        configured);
    assert_eq!(configured.report()["max_definitions"], 32);
    assert_eq!(configured.report()["max_unlocks"], 64);
    assert!(AchievementSettings::new(0, 64).is_err());
    assert!(AchievementSettings::new(32, 0).is_err());
}

#[test]
fn achievements_replays() {
    let mut first = AchievementRuntime::new(settings());
    let mut second = AchievementRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.define(definition("first-blood", "kills", 3)).unwrap();
        runtime.record("kills", 2).unwrap();
        runtime.record("kills", 1).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.unlocks().len(), 1);
}

#[test]
fn engine_exposes_achievement_tracker() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.achievements_report()["max_definitions"], 32);
}

#[test]
fn thresholds_are_stable() {
    let mut forward = AchievementRuntime::new(settings());
    let mut reversed = AchievementRuntime::new(settings());
    forward.define(definition("alpha", "kills", 3)).unwrap();
    forward.define(definition("beta", "kills", 5)).unwrap();
    reversed.define(definition("beta", "kills", 5)).unwrap();
    reversed.define(definition("alpha", "kills", 3)).unwrap();
    for runtime in [&mut forward, &mut reversed] {
        runtime.record("kills", 2).unwrap();
        runtime.record("kills", 1).unwrap();
        runtime.record("kills", 2).unwrap();
    }
    assert_eq!(forward.unlocks(), reversed.unlocks());
    assert_eq!(forward.unlocks().len(), 2);

    let before = forward.unlocks().len();
    forward.record("kills", 1).unwrap();
    assert_eq!(forward.unlocks().len(), before);
    assert_eq!(forward.counters()["kills"], 6);
    assert!(forward.record("kills", u64::MAX).is_err());
    assert_eq!(forward.counters()["kills"], 6);

    let replayed = AchievementRuntime::from_json(&forward.to_json()).unwrap();
    assert_eq!(replayed, forward);
    assert_eq!(replayed.to_json(), forward.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "achievements-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("achievements-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "achievements-game".to_string() }
}
