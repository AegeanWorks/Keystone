//! Parity tests for the deterministic, CPU-only frame budget tracker.

use keystone as k;
use k::frame_budget::{BudgetRuntime, BudgetSettings};

fn settings() -> BudgetSettings {
    BudgetSettings::new(16_000, 64, 0.8).unwrap()
}

#[test]
fn settings_round_trip() {
    let original = settings();
    assert_eq!(original.report()["budget_micros"], 16_000);
    assert_eq!(original.report()["max_samples"], 64);
    assert_eq!(original.report()["warn_ratio"].as_f64().unwrap(), 0.8);
    assert_eq!(BudgetSettings::from_json(&original.to_json()).unwrap(), original);
    assert!(BudgetSettings::new(0, 64, 0.8).is_err());
    assert!(BudgetSettings::new(16_000, 0, 0.8).is_err());
    assert!(BudgetSettings::new(16_000, 64, 1.5).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = BudgetRuntime::new(settings());
    let mut second = BudgetRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.record("physics".to_string(), 2_000).unwrap();
        runtime.record("render".to_string(), 4_000).unwrap();
        assert_eq!(runtime.step(1.0 / 60.0).unwrap()["tick"], 1);
        runtime.record("physics".to_string(), 3_000).unwrap();
        assert_eq!(runtime.step(1.0 / 60.0).unwrap()["tick"], 2);
        runtime.step(1.0 / 60.0).unwrap();
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.record(String::new(), 100).is_err(), "blank stage must be rejected");
    assert!(first.step(f64::NAN).is_err(), "non-finite dt must be rejected");
}

#[test]
fn engine_exposes_frame_budget() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.budget_report()["budget_micros"], 16_000);
    engine.tick(None).unwrap();
    assert_eq!(engine.budget_report()["budget_micros"], 16_000);
}

#[test]
fn over_budget_is_deterministic_and_replayable() {
    let mut runtime = BudgetRuntime::new(settings());
    // 20_000us exceeds the 16_000us budget -> one over-budget tick.
    runtime.record("physics".to_string(), 12_000).unwrap();
    runtime.record("render".to_string(), 8_000).unwrap();
    runtime.step(1.0 / 60.0).unwrap();
    assert_eq!(runtime.over_budget(), 1);
    // Exactly at budget is not over budget.
    runtime.record("physics".to_string(), 16_000).unwrap();
    runtime.step(1.0 / 60.0).unwrap();
    assert_eq!(runtime.over_budget(), 1);
    // 18_000us exceeds budget again -> deterministic second increment.
    runtime.record("render".to_string(), 18_000).unwrap();
    runtime.step(1.0 / 60.0).unwrap();
    assert_eq!(runtime.over_budget(), 2);
    assert_eq!(runtime.report()["over_budget"], 2);

    let replay = BudgetRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.over_budget(), runtime.over_budget());
    assert_eq!(replay.to_json(), runtime.to_json());

    let mut left = BudgetRuntime::from_json(&runtime.to_json()).unwrap();
    let mut right = BudgetRuntime::from_json(&runtime.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(left.step(1.0 / 60.0).unwrap(), right.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(left.to_json(), right.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "budget-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("budget-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "budget-game".to_string() }
}
