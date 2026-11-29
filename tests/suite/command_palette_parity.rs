//! Deterministic fuzzy command palette parity contracts.

use keystone as k;
use k::command_palette::{CommandPalette, CommandSpec, PaletteSettings};

fn settings() -> PaletteSettings {
    PaletteSettings::new(8, 0, false).unwrap()
}

fn command(id: &str, title: &str) -> CommandSpec {
    CommandSpec {
        id: id.to_string(),
        title: title.to_string(),
        category: "test".to_string(),
    }
}

fn make_palette() -> CommandPalette {
    let mut palette = CommandPalette::new(settings());
    palette.register(command("file.save", "Save File")).unwrap();
    palette.register(command("view.viewport", "View Viewport")).unwrap();
    palette.register(command("edit.undo", "Undo")).unwrap();
    palette.set_query("sv".to_string());
    palette
}

#[test]
fn settings_serialize_and_validate() {
    let config = settings();
    let restored = PaletteSettings::from_json(&config.to_json()).unwrap();
    assert_eq!(restored, config);
    assert_eq!(config.report()["max_results"], 8);
    assert_eq!(config.report()["min_score"], 0);
    assert_eq!(config.report()["case_sensitive"], false);
    assert!(PaletteSettings::new(0, 0, false).is_err());
}

#[test]
fn palette_replays() {
    let mut first = make_palette();
    let mut replay = make_palette();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.query(), "sv");

    let results = first.results();
    assert!(!results.is_empty());
    for pair in results.windows(2) {
        assert!(pair[0].score >= pair[1].score);
        if pair[0].score == pair[1].score {
            assert!(pair[0].id <= pair[1].id);
        }
    }
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_command_palette() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.command_palette_report()["max_results"], 8);
}

#[test]
fn ranking_and_execution_are_deterministic() {
    let mut palette = make_palette();
    assert_eq!(palette.results().first().unwrap().id, "file.save");

    palette.set_query("zzz".to_string());
    assert!(palette.results().is_empty());

    palette.set_query("sv".to_string());
    assert_eq!(palette.execute("file.save").unwrap(), "file.save");
    assert_eq!(palette.history().len(), 1);
    assert_eq!(palette.history()[0], "file.save");
    assert!(palette.execute("missing").is_err());

    let replayed = CommandPalette::from_json(&palette.to_json()).unwrap();
    assert_eq!(replayed.results(), palette.results());
    assert_eq!(replayed.report(), palette.report());
    assert_eq!(replayed.history(), palette.history());
    assert_eq!(replayed.query(), palette.query());
    assert_eq!(replayed.settings(), palette.settings());

    let fresh = make_palette();
    let clone = CommandPalette::from_json(&fresh.to_json()).unwrap();
    assert_eq!(fresh.results(), clone.results());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "palette-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("palette-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "palette-game".to_string() }
}
