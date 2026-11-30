//! Deterministic hit feedback parity contracts.

use keystone as k;
use k::hit_feedback::{FeedbackRuntime, FeedbackSettings, HitKind};

#[test]
fn settings_round_trip() {
    let settings = FeedbackSettings::new(64, 2.0, 0.25).unwrap();
    assert_eq!(settings.report()["max_events"], 64);
    assert_eq!(settings.report()["crit_multiplier"], 2.0);
    assert_eq!(settings.report()["block_multiplier"], 0.25);
    assert_eq!(FeedbackSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(FeedbackSettings::new(0, 2.0, 0.25).is_err());
    assert!(FeedbackSettings::new(64, f64::NAN, 0.25).is_err());
    assert!(FeedbackSettings::new(64, 2.0, f64::INFINITY).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = FeedbackRuntime::new(FeedbackSettings::new(64, 2.0, 0.25).unwrap());
    let mut second = FeedbackRuntime::new(FeedbackSettings::new(64, 2.0, 0.25).unwrap());
    for runtime in [&mut first, &mut second] {
        assert_eq!(runtime.record(11, 10.0, HitKind::Normal).unwrap(), 10.0);
        assert_eq!(runtime.record(11, 10.0, HitKind::Critical).unwrap(), 20.0);
        assert_eq!(runtime.record(12, 10.0, HitKind::Blocked).unwrap(), 2.5);
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.events(), second.events());
    assert_eq!(first.totals(), second.totals());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_hit_feedback() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.feedback_report()["max_events"], 64);
    engine.tick(None).unwrap();
    assert_eq!(engine.feedback_report()["max_events"], 64);
}

#[test]
fn kind_multipliers_and_json_replay() {
    assert_eq!(HitKind::Normal.as_str(), "normal");
    assert_eq!(HitKind::Critical.as_str(), "critical");
    assert_eq!(HitKind::Blocked.as_str(), "blocked");
    assert_eq!(HitKind::Miss.as_str(), "miss");
    assert_eq!(HitKind::from_str("critical").unwrap(), HitKind::Critical);
    assert!(HitKind::from_str("unknown").is_err());

    let mut runtime = FeedbackRuntime::new(FeedbackSettings::new(8, 2.0, 0.25).unwrap());
    let normal = runtime.record(1, 10.0, HitKind::Normal).unwrap();
    let critical = runtime.record(1, 10.0, HitKind::Critical).unwrap();
    let blocked = runtime.record(2, 10.0, HitKind::Blocked).unwrap();
    let miss = runtime.record(2, 10.0, HitKind::Miss).unwrap();
    assert!(critical > normal && normal > blocked && blocked > miss);
    assert_eq!([normal, critical, blocked, miss], [10.0, 20.0, 2.5, 0.0]);
    assert_eq!(runtime.totals()[&1], 30.0);
    assert_eq!(runtime.totals()[&2], 2.5);
    runtime.step(0.016).unwrap();

    let replay = FeedbackRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.events(), runtime.events());
    assert_eq!(replay.totals(), runtime.totals());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.settings(), runtime.settings());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "feedback-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("feedback-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "feedback-game".to_string() }
}
