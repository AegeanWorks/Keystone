//! Parity contracts for deterministic, CPU-only impostor LOD selection.

use keystone as k;
use k::impostor_lod::{ImpostorCandidate, ImpostorRuntime, ImpostorSettings};

fn settings() -> ImpostorSettings {
    ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.1, 16).unwrap()
}

fn candidate() -> ImpostorCandidate {
    ImpostorCandidate::new("obj", [0.0, 0.0, 0.0], 1.0).unwrap()
}

#[test]
fn settings_round_trip_and_validate() {
    let config = settings();
    assert_eq!(config.report()["bins"], 8);
    assert_eq!(config.report()["screen_height"], 48);
    assert_eq!(config.report()["switch_pixels"], 96.0);
    assert_eq!(ImpostorSettings::from_json(&config.to_json()).unwrap(), config);
    assert!(ImpostorSettings::new(8, 48, 60.0, 96.0, 2.0, 0.1, 0).is_err());
    assert!(ImpostorSettings::new(2, 48, 60.0, 96.0, 2.0, 0.1, 16).is_err());
}

#[test]
fn impostor_replays() {
    let mut first = ImpostorRuntime::new(settings());
    let mut replay = ImpostorRuntime::from_json(&first.to_json()).unwrap();
    first.add_candidate(candidate()).unwrap();
    replay.add_candidate(candidate()).unwrap();
    for _ in 0..3 {
        assert_eq!(
            first.step([0.0, 0.0, 10.0]).unwrap(),
            replay.step([0.0, 0.0, 10.0]).unwrap(),
        );
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.views().len(), 1);
    assert!((first.views()[0].bin as usize) < settings().bins);
}

#[test]
fn engine_exposes_impostor_lod() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.impostor_report()["bins"], 8);
}

#[test]
fn azimuth_bins_and_hysteresis_are_stable() {
    let mut runtime = ImpostorRuntime::new(settings());
    runtime.add_candidate(candidate()).unwrap();

    runtime.step([0.0, 0.0, 10.0]).unwrap();
    assert_eq!(runtime.views()[0].bin as usize, settings().bins / 2);
    runtime.step([0.0, 0.0, -10.0]).unwrap();
    assert_eq!(runtime.views()[0].bin as usize, 0);

    // Just outside the switch threshold: hysteresis keeps the impostor level.
    runtime.step([0.0, 0.0, 2.0]).unwrap();
    assert_eq!(runtime.views()[0].level, 1);
    runtime.step([0.0, 0.0, 0.83]).unwrap();
    assert_eq!(runtime.views()[0].level, 1);
    // Well inside the threshold it switches back to a mesh.
    runtime.step([0.0, 0.0, 0.5]).unwrap();
    assert_eq!(runtime.views()[0].level, 0);
    // Returning to the band keeps the mesh level instead of thrashing.
    runtime.step([0.0, 0.0, 0.83]).unwrap();
    assert_eq!(runtime.views()[0].level, 0);

    let corners = ImpostorRuntime::billboard_corners(
        [0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [0.0, 1.0, 0.0], 0.5,
    ).unwrap();
    assert_eq!(corners.len(), 4);
    for corner in corners {
        for axis in corner {
            assert!(axis.is_finite());
        }
    }

    let mut replay = ImpostorRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(runtime.to_json(), replay.to_json());
    assert_eq!(runtime.step([0.0, 0.0, 4.0]).unwrap(), replay.step([0.0, 0.0, 4.0]).unwrap());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "impostor-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("impostor-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "impostor-game".to_string() }
}
