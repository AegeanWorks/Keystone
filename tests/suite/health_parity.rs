//! Deterministic health and damage runtime parity contracts (Wave 7).

use keystone as k;
use k::health::{DamageKind, HealthRuntime, HealthSettings};

fn settings() -> HealthSettings { HealthSettings::new(100.0, 2.0).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let settings = HealthSettings::new(100.0, 1.0).unwrap();
    assert_eq!(HealthSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(settings.report()["default_max"], 100.0);
    assert!(HealthSettings::new(0.0, 1.0).is_err());
    assert_eq!(DamageKind::from_str("fire").unwrap(), DamageKind::Fire);
    assert!(DamageKind::from_str("unknown").is_err());
}

#[test]
fn health_replays() {
    let mut first = HealthRuntime::new(settings());
    let mut second = HealthRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.register(1).unwrap();
        runtime.register(2).unwrap();
        runtime.queue_damage(1, 2, DamageKind::Physical, 12.0).unwrap();
        runtime.queue_damage(2, 1, DamageKind::Fire, 24.0).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.damage_total() > 0.0);
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_health() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.health_report()["default_max"], 100.0);
}

#[test]
fn shield_death_and_regen_deterministic() {
    let mut shielded = HealthRuntime::new(settings());
    shielded.register(7).unwrap();
    shielded.entities_mut().get_mut(&7).unwrap().shield = 10.0;
    let applied = shielded.apply(1, 7, DamageKind::Fire, 40.0).unwrap();
    assert_eq!(applied, 20.0); // 40 * (1 - 0.25) - 10 absorbed by shield
    assert_eq!(shielded.entities()[&7].current, 80.0);
    assert_eq!(shielded.entities()[&7].shield, 0.0);

    let mut first = HealthRuntime::new(settings());
    let mut second = HealthRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.register(7).unwrap();
        runtime.apply(1, 7, DamageKind::Physical, 40.0).unwrap();
        runtime.apply(1, 7, DamageKind::Physical, 40.0).unwrap();
        assert_eq!(runtime.entities()[&7].current, 20.0);
        runtime.apply(1, 7, DamageKind::Physical, 30.0).unwrap();
        assert_eq!(runtime.entities()[&7].current, 0.0);
        assert!(!runtime.entities()[&7].alive);
        assert_eq!(runtime.deaths(), 1);
        runtime.heal(7, 20.0).unwrap();
        assert_eq!(runtime.entities()[&7].current, 20.0);
        assert!(!runtime.entities()[&7].alive);
        runtime.apply(1, 7, DamageKind::Physical, 50.0).unwrap();
        assert_eq!(runtime.entities()[&7].current, 0.0);
        assert_eq!(runtime.deaths(), 1);
    }

    let mut forward = HealthRuntime::new(settings());
    let mut reversed = HealthRuntime::new(settings());
    forward.register(7).unwrap();
    forward.register(9).unwrap();
    reversed.register(9).unwrap();
    reversed.register(7).unwrap();
    for runtime in [&mut forward, &mut reversed] {
        runtime.apply(9, 7, DamageKind::Physical, 20.0).unwrap();
        runtime.step(1.0).unwrap();
    }
    assert_eq!(forward.report(), reversed.report());
    assert_eq!(forward.entities()[&7].current, 82.0);
    assert_eq!(HealthRuntime::from_json(&forward.to_json()).unwrap(), forward);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "health-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("health-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "health-game".to_string() }
}
