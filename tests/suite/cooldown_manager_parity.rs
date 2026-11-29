//! Deterministic cooldown manager parity contracts.

use keystone as k;
use k::cooldown_manager::{CooldownRuntime, CooldownSettings};

#[test]
fn settings_round_trip() {
    let settings = CooldownSettings::new(32, 64).unwrap();
    assert_eq!(settings.report()["max_abilities"], 32);
    assert_eq!(settings.report()["max_events"], 64);
    assert_eq!(CooldownSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(CooldownSettings::new(0, 1).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = CooldownRuntime::new(CooldownSettings::new(4, 8).unwrap());
    let mut second = CooldownRuntime::new(CooldownSettings::new(4, 8).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.register("dash".to_string(), 1.0).unwrap();
        runtime.register("blast".to_string(), 0.5).unwrap();
        assert!(runtime.trigger("dash").unwrap());
        assert!(runtime.trigger("blast").unwrap());
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
}

#[test]
fn engine_exposes_cooldown_manager() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.cooldown_report()["max_abilities"], 32);
    engine.tick(None).unwrap();
    assert_eq!(engine.cooldown_report()["max_abilities"], 32);
}

#[test]
fn readiness_gates_triggers_and_events_replay() {
    let mut runtime = CooldownRuntime::new(CooldownSettings::new(2, 3).unwrap());
    runtime.register("a".to_string(), 1.0).unwrap();
    runtime.register("b".to_string(), 1.0).unwrap();
    assert!(runtime.ready("a").unwrap());
    assert!(runtime.trigger("a").unwrap());
    assert!(!runtime.ready("a").unwrap());
    assert!(!runtime.trigger("a").unwrap());
    assert!(runtime.ready("missing").is_err());
    runtime.step(0.5).unwrap();
    assert!(runtime.trigger("b").unwrap());
    runtime.step(0.5).unwrap();
    assert!(runtime.ready("a").unwrap());
    assert!(!runtime.ready("b").unwrap());
    let kinds: Vec<&str> = runtime.events().iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, vec!["started", "started", "ready"]);
    let replay = CooldownRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.events(), runtime.events());
    assert_eq!(replay.to_json(), runtime.to_json());
}


#[test]
fn midrun_restore_continues_identically() {
    let mut first = CooldownRuntime::new(CooldownSettings::new(8, 16).unwrap());
    first.register("dash".into(), 0.25).unwrap();
    first.trigger("dash").unwrap();
    first.step(0.1).unwrap();
    let mut replay = CooldownRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.05).unwrap(), replay.step(0.05).unwrap());
    }
    assert_eq!(first.to_json(), replay.to_json());
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "cooldowns-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("cooldowns-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "cooldowns-game".to_string() }
}
