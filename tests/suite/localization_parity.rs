//! Deterministic localization contracts.

use keystone as k;
use k::localization::{LocaleSettings, LocalizationRuntime, StringEntry};

fn settings(pseudo: bool) -> LocaleSettings {
    LocaleSettings::new("en", vec!["en".to_string()], vec![], pseudo, 8).unwrap()
}

fn item() -> StringEntry {
    StringEntry::new("item", "item")
        .with_translation("en#one", "one item")
        .with_translation("en#other", "many items")
        .with_translation("en", "item")
}

fn runtime(pseudo: bool) -> LocalizationRuntime {
    let mut runtime = LocalizationRuntime::new(settings(pseudo));
    runtime.add_entry(item()).unwrap();
    runtime.add_entry(
        StringEntry::new("greeting", "hello").with_translation("en", "hello"),
    ).unwrap();
    runtime
}

#[test]
fn settings_serialize_and_validate() {
    let config = settings(false);
    let restored = LocaleSettings::from_json(&config.to_json()).unwrap();
    assert_eq!(restored, config);
    assert_eq!(config.report()["batch"], 8);
    assert_eq!(config.report()["default_locale"], "en");
    assert!(LocaleSettings::new("", vec!["en".to_string()], vec![], false, 8).is_err());
    assert!(LocaleSettings::new("en", vec!["en".to_string()], vec![], false, 0).is_err());
}

#[test]
fn localization_replays() {
    let mut first = runtime(false);
    let mut replay = runtime(false);
    for _ in 0..3 {
        first.request("greeting".to_string(), "en".to_string(), 1);
        replay.request("greeting".to_string(), "en".to_string(), 1);
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.queue_len(), 0);
    assert!(first.resolved().iter().all(|result| !result.text.is_empty()));
    assert!(first.step(f64::NAN).is_err());

    let mut pseudo = runtime(true);
    pseudo.request("greeting".to_string(), "en".to_string(), 1);
    pseudo.step(1.0 / 60.0).unwrap();
    assert_ne!(pseudo.resolved()[0].text, first.resolved()[0].text);
}

#[test]
fn engine_exposes_localization() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.localization_report()["default_locale"], "en");
}

#[test]
fn fallback_and_plural_are_deterministic() {
    let mut first = runtime(false);
    let mut replay = LocalizationRuntime::from_json(&first.to_json()).unwrap();
    for count in [1, 2] {
        first.request("item".to_string(), "en".to_string(), count);
        replay.request("item".to_string(), "en".to_string(), count);
        first.step(1.0 / 60.0).unwrap();
        replay.step(1.0 / 60.0).unwrap();
    }
    let results = first.resolved();
    assert_eq!(results.len(), 2);
    assert_ne!(results[0].text, results[1].text);
    assert_eq!(results[0].text, "one item");
    assert_eq!(results[1].text, "many items");
    assert_eq!(results[0].plural_category, "one");
    assert_eq!(results[1].plural_category, "other");
    assert!(results.iter().all(|result| !result.missing));
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());

    let config = LocaleSettings::new(
        "en", vec!["en".to_string(), "fr".to_string()], vec![], false, 8,
    ).unwrap();
    let mut fallback = LocalizationRuntime::new(config);
    fallback.add_entry(item()).unwrap();
    fallback.request("item".to_string(), "fr".to_string(), 1);
    fallback.step(1.0 / 60.0).unwrap();
    assert_eq!(fallback.resolved()[0].text, "one item");
    assert_eq!(fallback.resolved()[0].resolved_locale, "en");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "localization-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("localization-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "localization-game".to_string() }
}
