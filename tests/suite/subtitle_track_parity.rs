//! Deterministic subtitle scheduling and replay contracts.
//!
//! These tests exercise the pure runtime directly; there is no GPU path.

use keystone as k;
use k::subtitle_track::{Caption, SubtitleRuntime, SubtitleSettings};

fn settings(max_lines: usize) -> SubtitleSettings {
    SubtitleSettings::new("en", max_lines, 0.25).unwrap()
}

fn caption(id: &str, start_s: f64, end_s: f64, priority: u8) -> Caption {
    Caption {
        id: id.to_string(),
        text: format!("text-{}", id),
        start_s,
        end_s,
        priority,
    }
}

fn runtime(max_lines: usize) -> SubtitleRuntime {
    let mut runtime = SubtitleRuntime::new(settings(max_lines));
    runtime.add_caption(caption("a", 0.0, 1.0, 1)).unwrap();
    runtime.add_caption(caption("b", 1.0, 2.0, 1)).unwrap();
    runtime
}

#[test]
fn settings_serialize_and_validate() {
    let config = SubtitleSettings::new("en", 2, 0.25).unwrap();
    let restored = SubtitleSettings::from_json(&config.to_json()).unwrap();
    assert_eq!(restored, config);
    assert_eq!(config.report()["locale"], "en");
    assert_eq!(config.report()["max_lines"], 2);
    assert_eq!(config.report()["safe_margin_s"], 0.25);
    assert!(SubtitleSettings::new("en", 0, 0.25).is_err());
}

#[test]
fn subtitle_replays() {
    let mut first = runtime(2);
    let mut replay = runtime(2);
    first.seek(0.0).unwrap();
    replay.seek(0.0).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(!first.active().is_empty());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_subtitle_track() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.subtitle_report()["locale"], "en");
}

#[test]
fn boundaries_and_priority_are_deterministic() {
    let mut boundaries = SubtitleRuntime::new(settings(8));
    boundaries.add_caption(caption("only", 1.0, 2.0, 1)).unwrap();
    boundaries.seek(1.0).unwrap();
    assert_eq!(boundaries.active()[0].id, "only");
    boundaries.seek(2.25).unwrap();
    assert!(boundaries.active().is_empty());

    let mut ranked = SubtitleRuntime::new(settings(2));
    ranked.add_caption(caption("low", 1.0, 2.0, 1)).unwrap();
    ranked.add_caption(caption("high", 1.0, 2.0, 9)).unwrap();
    ranked.add_caption(caption("mid", 1.0, 2.0, 5)).unwrap();
    ranked.seek(1.0).unwrap();
    let active = ranked.active();
    assert_eq!(active.len(), 2);
    assert_eq!(active[0].id, "high");
    assert_eq!(active[1].id, "mid");

    let replay = SubtitleRuntime::from_json(&ranked.to_json()).unwrap();
    assert_eq!(replay.active(), active);
    assert_eq!(replay.report(), ranked.report());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "subtitle-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("subtitle-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "subtitle-game".to_string() }
}
