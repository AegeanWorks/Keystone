//! Deterministic replay bookmark parity contracts.

use keystone as k;
use k::replay_bookmarks::{BookmarkRuntime, BookmarkSettings};

#[test]
fn settings_round_trip() {
    let settings = BookmarkSettings::new(32, 64).unwrap();
    assert_eq!(settings.report()["max_bookmarks"], 32);
    assert_eq!(settings.report()["max_label_len"], 64);
    assert_eq!(BookmarkSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert!(BookmarkSettings::new(0, 1).is_err());
    assert!(BookmarkSettings::new(1, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = BookmarkRuntime::new(BookmarkSettings::new(32, 64).unwrap());
    let mut second = BookmarkRuntime::new(BookmarkSettings::new(32, 64).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.mark("start".into(), "d0".into()).unwrap();
        runtime.step(0.5).unwrap();
        runtime.mark("mid".into(), "d1".into()).unwrap();
        runtime.step(0.5).unwrap();
        runtime.mark("end".into(), "d2".into()).unwrap();
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 2);
}

#[test]
fn engine_exposes_replay_bookmarks() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.bookmarks_report()["max_bookmarks"], 32);
    engine.tick(None).unwrap();
    assert_eq!(engine.bookmarks_report()["max_bookmarks"], 32);
}

#[test]
fn ordered_marks_jump_and_json_replay() {
    let mut runtime = BookmarkRuntime::new(BookmarkSettings::new(8, 16).unwrap());
    let a = runtime.mark("c".into(), "3".into()).unwrap();
    let b = runtime.mark("b".into(), "2".into()).unwrap();
    runtime.step(1.0).unwrap();
    let c = runtime.mark("a".into(), "1".into()).unwrap();
    assert_eq!((a.id, b.id, c.id), (0, 1, 2));
    assert_eq!(runtime.jump(a.id).unwrap(), Some(0));
    assert_eq!(runtime.jump(c.id).unwrap(), Some(1));
    assert_eq!(runtime.jump(99).unwrap(), None);
    let labels: Vec<&str> = runtime.bookmarks().iter()
        .map(|bookmark| bookmark.label.as_str()).collect();
    assert_eq!(labels, vec!["c", "b", "a"]);
    assert!(runtime.remove(b.id).unwrap());
    assert!(!runtime.remove(b.id).unwrap());
    assert_eq!(runtime.bookmarks().len(), 2);
    let replay = BookmarkRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.bookmarks(), runtime.bookmarks());
    assert_eq!(replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "bookmarks-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("bookmarks-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "bookmarks-game".to_string() }
}
