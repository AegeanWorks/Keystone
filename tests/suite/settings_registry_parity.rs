//! Parity tests for the deterministic, CPU-only project settings registry.

use keystone as k;
use k::settings_registry::{RegistryRuntime, RegistrySettings, Setting};

fn settings() -> RegistrySettings {
    RegistrySettings::new(64, 32).unwrap()
}

#[test]
fn settings_round_trip() {
    let original = settings();
    let decoded = RegistrySettings::from_json(&original.to_json()).unwrap();
    assert_eq!(decoded, original);
    assert_eq!(decoded.report()["max_settings"], 64);
    assert_eq!(decoded.report()["max_history"], 32);
    assert!(RegistrySettings::new(0, 32).is_err());
    assert!(RegistrySettings::new(64, 0).is_err());
}

#[test]
fn two_runtimes_replay_identically() {
    let mut first = RegistryRuntime::new(settings());
    let mut second = RegistryRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.set("quality".to_string(), "low".to_string(), "render".to_string()).unwrap();
        runtime.set("vsync".to_string(), "on".to_string(), "display".to_string()).unwrap();
        assert_eq!(runtime.get("quality").unwrap().as_deref(), Some("low"));
        assert_eq!(runtime.unset("vsync").unwrap().as_deref(), Some("on"));
        assert_eq!(runtime.get("vsync").unwrap(), None);
    }
    assert_eq!(first.values().get("quality"), Some(&Setting {
        key: "quality".to_string(),
        value: "low".to_string(),
        category: "render".to_string(),
    }));
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(f64::INFINITY).is_err());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_settings_registry() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.settings_report()["max_settings"], 64);
}

#[test]
fn history_is_bounded_and_json_replay_equal() {
    let mut runtime = RegistryRuntime::new(RegistrySettings::new(8, 2).unwrap());
    for i in 0..5 {
        runtime.set(
            format!("key{i}"),
            format!("value{i}"),
            "core".to_string(),
        ).unwrap();
    }
    assert_eq!(runtime.events().len(), 2);
    assert_eq!(runtime.events()[0].key, "key3");
    assert_eq!(runtime.events()[1].key, "key4");

    let replay = RegistryRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.events(), runtime.events());
}

struct TestGame;

impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "settings-game" }

    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("settings-game"))
    }

    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }

    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }

    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }

    fn status(&self) -> String { "settings-game".to_string() }
}
