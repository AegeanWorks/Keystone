//! Deterministic CPU particle emitter shape sampler parity contracts.

use keystone as k;
use k::particle_emitter_shapes::{EmitterRuntime, EmitterSettings, EmitterShape};

fn settings() -> EmitterSettings {
    EmitterSettings::new(EmitterShape::Circle, 7, 2.0, 4.0, 4.0, 64).unwrap()
}

#[test]
fn settings_round_trip() {
    let s = settings();
    assert_eq!(EmitterSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["shape"], "circle");
    assert_eq!(s.report()["radius"], 2.0);
    assert_eq!(s.report()["max_particles"], 64);
    assert_eq!(EmitterShape::Point.as_str(), "point");
    assert_eq!(EmitterShape::from_str("sphere").unwrap(), EmitterShape::Sphere);
    assert!(EmitterShape::from_str("capsule").is_err());
    assert!(EmitterSettings::new(EmitterShape::Box, 7, 2.0, 0.0, 4.0, 8).is_err());
    assert!(EmitterSettings::new(EmitterShape::Box, 7, 2.0, 4.0, 4.0, 0).is_err());
}

#[test]
fn emit_and_step_replay() {
    let mut first = EmitterRuntime::new(settings()).unwrap();
    let mut replay = EmitterRuntime::from_json(&first.to_json()).unwrap();
    let batch = first.emit(8).unwrap();
    assert_eq!(batch, replay.emit(8).unwrap());
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.to_json()["tick"], 3);
    assert_eq!(first.report()["schema"], 1);
    assert_eq!(first.report()["issued"], 8);
    assert_eq!(first.report()["cached"], 8);
    assert_eq!(first.issued(), 8);
    assert_eq!(first.samples().len(), 8);
    assert!(first.step(0.0).is_err());
    assert!(first.emit(0).is_err());
}

#[test]
fn engine_exposes_particle_emitter_shapes() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.emitter_report()["shape"], "circle");
}

#[test]
fn shapes_produce_distinct_samples_and_replay() {
    let shapes = [
        EmitterShape::Point,
        EmitterShape::Circle,
        EmitterShape::Box,
        EmitterShape::Ring,
        EmitterShape::Sphere,
    ];
    let mut batches: Vec<Vec<k::particle_emitter_shapes::EmitSample>> = Vec::new();
    for shape in shapes {
        let settings = EmitterSettings::new(shape, 7, 2.0, 3.0, 6.0, 32).unwrap();
        let mut runtime = EmitterRuntime::new(settings).unwrap();
        let produced = runtime.emit(4).unwrap();
        let mut replay = EmitterRuntime::from_json(&runtime.to_json()).unwrap();
        assert_eq!(replay.samples(), runtime.samples());
        assert_eq!(replay.to_json(), runtime.to_json());
        assert_eq!(replay.emit(1).unwrap(), runtime.emit(1).unwrap());
        batches.push(produced);
    }
    for i in 0..batches.len() {
        for j in (i + 1)..batches.len() {
            assert_ne!(batches[i], batches[j], "each shape must produce distinct samples");
        }
    }
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "emitter-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("emitter-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "emitter-game".to_string() }
}
