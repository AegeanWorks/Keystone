//! Deterministic audio playlist scheduler parity contracts.

use keystone as k;
use k::audio_playlist::{PlayMode, PlaylistRuntime, PlaylistSettings, Track};

#[test]
fn settings_round_trip() {
    let settings = PlaylistSettings::new(8, PlayMode::Loop, 7).unwrap();
    assert_eq!(settings.report()["max_tracks"], 8);
    assert_eq!(settings.report()["mode"], "loop");
    assert_eq!(PlaylistSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(PlayMode::from_str("shuffle").unwrap(), PlayMode::Shuffle);
    assert_eq!(PlayMode::Shuffle.as_str(), "shuffle");
    assert!(PlaylistSettings::new(0, PlayMode::Sequential, 7).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = PlaylistRuntime::new(PlaylistSettings::new(4, PlayMode::Loop, 7).unwrap());
    let mut second = PlaylistRuntime::new(PlaylistSettings::new(4, PlayMode::Loop, 7).unwrap());
    for runtime in [&mut first, &mut second] {
        runtime.add(Track { id: 1, name: "alpha".into(), duration: 1.0 }).unwrap();
        runtime.add(Track { id: 2, name: "beta".into(), duration: 1.0 }).unwrap();
        runtime.play().unwrap();
        for _ in 0..3 {
            runtime.step(0.5).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.events().len(), 2);
}

#[test]
fn engine_exposes_audio_playlist() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.playlist_report()["max_tracks"], 8);
    engine.tick(None).unwrap();
    assert_eq!(engine.playlist_report()["max_tracks"], 8);
}

#[test]
fn modes_are_distinct_and_json_replay_equal() {
    let mut sequences: Vec<Vec<u32>> = Vec::new();
    for mode in [PlayMode::Sequential, PlayMode::Loop, PlayMode::Shuffle] {
        let mut runtime = PlaylistRuntime::new(PlaylistSettings::new(4, mode, 7).unwrap());
        for (id, name) in [(1, "a"), (2, "b"), (3, "c")] {
            runtime.add(Track { id, name: name.into(), duration: 1.0 }).unwrap();
        }
        runtime.play().unwrap();
        for _ in 0..6 {
            runtime.step(1.0).unwrap();
        }
        let sequence: Vec<u32> = runtime.events().iter()
            .filter(|event| event.kind == "finished")
            .map(|event| event.track)
            .collect();
        let replay = PlaylistRuntime::from_json(&runtime.to_json()).unwrap();
        assert_eq!(replay.report(), runtime.report());
        assert_eq!(replay.events(), runtime.events());
        assert_eq!(replay.to_json(), runtime.to_json());
        sequences.push(sequence);
    }
    assert_ne!(sequences[0], sequences[1]);
    assert_ne!(sequences[0], sequences[2]);
    assert_ne!(sequences[1], sequences[2]);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "playlist-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("playlist-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "playlist-game".to_string() }
}
