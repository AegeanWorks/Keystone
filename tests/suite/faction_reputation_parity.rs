//! Deterministic faction reputation parity contracts (CPU-only).

use keystone as k;
use k::faction_reputation::{FactionSettings, ReputationRuntime, ReputationTier};

fn settings() -> FactionSettings {
    FactionSettings::new(16, 64, 25, 75).unwrap()
}

#[test]
fn settings_round_trip() {
    let configured = settings();
    assert_eq!(
        FactionSettings::from_json(&configured.to_json()).unwrap(),
        configured);
    assert_eq!(configured.report()["max_factions"], 16);
    assert_eq!(configured.report()["friendly_at"], 25);
    assert_eq!(configured.report()["allied_at"], 75);
    assert!(FactionSettings::new(0, 64, 25, 75).is_err());
    assert!(FactionSettings::new(16, 0, 25, 75).is_err());
    assert!(FactionSettings::new(16, 64, 0, 75).is_err());
    assert!(FactionSettings::new(16, 64, 25, 25).is_err());
}

#[test]
fn negative_delta_yields_hostile() {
    let mut runtime = ReputationRuntime::new(settings());
    runtime.register("guild".to_string()).unwrap();
    let event = runtime.change("guild", -40).unwrap();
    assert_eq!(event.tier, ReputationTier::Hostile);
    assert_eq!(event.value, -40);
    assert_eq!(runtime.tier("guild").unwrap(), ReputationTier::Hostile);
    assert_eq!(runtime.report()["hostile"], 1);
    let clamped = runtime.change("guild", -1000).unwrap();
    assert_eq!(clamped.value, -1000);
    assert_eq!(clamped.tier, ReputationTier::Hostile);
    assert_eq!(runtime.tier("guild").unwrap(), ReputationTier::Hostile);
}

#[test]
fn reputations_replay() {
    let mut first = ReputationRuntime::new(settings());
    let mut second = ReputationRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.register("alpha".to_string()).unwrap();
        runtime.register("beta".to_string()).unwrap();
        runtime.change("alpha", 24).unwrap();
        runtime.change("alpha", 1).unwrap();
        runtime.change("alpha", 50).unwrap();
        runtime.change("beta", -10).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.to_json()["tick"], 3);

    // Tier ranks and string forms are stable across runtimes.
    let tiers = [
        ReputationTier::Hostile,
        ReputationTier::Neutral,
        ReputationTier::Friendly,
        ReputationTier::Allied,
    ];
    for (index, tier) in tiers.iter().enumerate() {
        assert_eq!(tier.rank(), index as u8);
        assert_eq!(ReputationTier::from_str(tier.as_str()).unwrap(), *tier);
    }
    assert!(ReputationTier::Hostile.rank() < ReputationTier::Allied.rank());

    // Threshold boundaries: 24 Neutral, 25 Friendly, 75 Allied, <0 Hostile.
    assert_eq!(first.tier("alpha").unwrap(), ReputationTier::Allied);
    assert_eq!(first.tier("beta").unwrap(), ReputationTier::Hostile);
    assert_eq!(ReputationTier::Neutral.rank() + 1, ReputationTier::Friendly.rank());

    let replayed = ReputationRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replayed, first);
    assert_eq!(replayed.to_json(), first.to_json());
    assert_eq!(replayed.report(), first.report());
}

#[test]
fn engine_exposes_faction_reputation() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.faction_report()["max_factions"], 16);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "reputation-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("reputation-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "reputation-game".to_string() }
}
