//! Deterministic CPU audio occlusion parity contracts.

use keystone as k;
use k::audio_occlusion::{Occluder, OcclusionRuntime, OcclusionSettings};

fn settings() -> OcclusionSettings {
    OcclusionSettings::new(16, 0.2, 0.5).unwrap()
}

fn wall(id: u32, attenuation: f64) -> Occluder {
    Occluder {
        id,
        min_x: -1.0,
        min_y: -1.0,
        max_x: 3.0,
        max_y: 1.0,
        attenuation,
    }
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(OcclusionSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["max_occluders"], 16);
    assert!(OcclusionSettings::new(0, 0.2, 0.5).is_err());
}

#[test]
fn occlusion_replays() {
    let mut first = OcclusionRuntime::new(settings());
    let mut replay = OcclusionRuntime::new(settings());
    first.add_occluder(wall(1, 0.25)).unwrap();
    replay.add_occluder(wall(1, 0.25)).unwrap();

    for _ in 0..3 {
        assert_eq!(
            first.trace([0.0, 0.0], [2.0, 0.0]).unwrap(),
            replay.trace([0.0, 0.0], [2.0, 0.0]).unwrap(),
        );
        assert_eq!(
            first.step(1.0 / 60.0).unwrap(),
            replay.step(1.0 / 60.0).unwrap(),
        );
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.samples().len(), 3);
    let sample = &first.samples()[0];
    assert!(sample.gain < 1.0);
    assert!(sample.blocked);
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_audio_occlusion() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.audio_occlusion_report()["max_occluders"], 16);
}

#[test]
fn blocking_and_clear_paths_are_deterministic() {
    let mut runtime = OcclusionRuntime::new(settings());
    let clear = runtime.trace([0.0, 0.0], [2.0, 0.0]).unwrap();
    assert_eq!(clear.gain, 1.0);
    assert!(!clear.blocked);

    runtime.add_occluder(wall(1, 0.25)).unwrap();
    let blocked = runtime.trace([0.0, 0.0], [2.0, 0.0]).unwrap();
    assert!(blocked.gain < 1.0);
    assert!(blocked.blocked);

    let replay = OcclusionRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.samples(), runtime.samples());
    assert_eq!(replay.occluders(), runtime.occluders());

    let mut ascending = OcclusionRuntime::new(settings());
    ascending.add_occluder(wall(7, 0.25)).unwrap();
    ascending.add_occluder(wall(2, 0.5)).unwrap();
    let mut descending = OcclusionRuntime::new(settings());
    descending.add_occluder(wall(2, 0.5)).unwrap();
    descending.add_occluder(wall(7, 0.25)).unwrap();
    assert_eq!(ascending.occluders(), descending.occluders());
    assert_eq!(
        ascending.trace([0.0, 0.0], [2.0, 0.0]).unwrap(),
        descending.trace([0.0, 0.0], [2.0, 0.0]).unwrap(),
    );
}


#[test]
fn smoothing_changes_gain_and_midrun_replay_holds() {
    let make = |smoothing: f64| {
        let mut runtime = OcclusionRuntime::new(OcclusionSettings::new(16, 0.2, smoothing).unwrap());
        runtime.add_occluder(Occluder { id: 1, min_x: -1.0, min_y: -1.0, max_x: 1.0,
            max_y: 1.0, attenuation: 0.5 }).unwrap();
        runtime.trace([-2.0, 0.0], [2.0, 0.0]).unwrap();
        runtime.trace([0.0, 3.0], [0.0, 5.0]).unwrap();
        runtime
    };
    let instant = make(0.0);
    let smoothed = make(1.0);
    assert!((instant.samples()[1].gain - smoothed.samples()[1].gain).abs() > 1e-9,
        "smoothing must affect the second gain");
    let mut replay = OcclusionRuntime::from_json(&smoothed.to_json()).unwrap();
    replay.trace([-2.0, 0.0], [2.0, 0.0]).unwrap();
    let mut continued = smoothed;
    continued.trace([-2.0, 0.0], [2.0, 0.0]).unwrap();
    assert_eq!(replay.samples(), continued.samples());
}
struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "occlusion-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("occlusion-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "occlusion-game".to_string() }
}
