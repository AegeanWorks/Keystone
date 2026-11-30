//! Deterministic save migration planner parity contracts.

use keystone as k;
use k::save_migration::{MigrationResult, MigrationRuntime, MigrationSettings, MigrationStep};

fn settings() -> MigrationSettings {
    MigrationSettings::new(5, 1, 16).unwrap()
}

#[test]
fn settings_round_trip() {
    let value = settings();
    assert_eq!(value.report()["current_version"], 5);
    assert_eq!(value.report()["min_version"], 1);
    assert_eq!(value.report()["max_steps"], 16);
    assert_eq!(MigrationSettings::from_json(&value.to_json()).unwrap(), value);
    assert!(MigrationSettings::new(2, 3, 4).is_err());
    assert!(MigrationSettings::new(2, 1, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = MigrationRuntime::new(settings());
    let mut second = MigrationRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.add_step(MigrationStep { from: 1, to: 2, rule: "a".into() }).unwrap();
        runtime.add_step(MigrationStep { from: 2, to: 5, rule: "b".into() }).unwrap();
        assert_eq!(runtime.plan(1).unwrap().steps, vec!["a", "b"]);
        for _ in 0..3 {
            runtime.step(0.25).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_save_migration() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.migration_report()["current_version"], 5);
    engine.tick(None).unwrap();
    assert_eq!(engine.migration_report()["current_version"], 5);
}

#[test]
fn multi_step_plan_order_and_json_replay() {
    let mut runtime = MigrationRuntime::new(settings());
    runtime.add_step(MigrationStep { from: 3, to: 5, rule: "c".into() }).unwrap();
    runtime.add_step(MigrationStep { from: 1, to: 2, rule: "a".into() }).unwrap();
    runtime.add_step(MigrationStep { from: 2, to: 3, rule: "b".into() }).unwrap();
    let plan: MigrationResult = runtime.plan(1).unwrap();
    assert_eq!(plan.steps, vec!["a", "b", "c"]);
    assert_eq!(plan.from, 1);
    assert_eq!(plan.to, 5);
    assert!(plan.migrated);
    assert!(runtime.plan(0).is_err());
    assert!(runtime.plan(6).is_err());
    assert!(runtime.add_step(MigrationStep { from: 1, to: 2, rule: "dup".into() }).is_err());
    runtime.step(0.5).unwrap();
    let replay = MigrationRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.plan(1).unwrap(), plan);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "migration-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("migration-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "migration-game".to_string() }
}
