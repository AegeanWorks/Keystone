//! Deterministic reflection probe streaming contracts.

use keystone as k;
use k::math3d::Vec3;
use k::reflection_streaming::{ProbeSource, ReflectionStreamRuntime, StreamingSettings};

fn sources() -> Vec<ProbeSource> {
    vec![
        ProbeSource::new(1, Vec3::ZERO, 1.0).unwrap(),
        ProbeSource::new(2, Vec3::new(10.0, 0.0, 0.0), 2.0).unwrap(),
        ProbeSource::new(3, Vec3::new(30.0, 0.0, 0.0), 3.0).unwrap(),
    ]
}

#[test]
fn settings_and_sources_serialize() {
    let s = StreamingSettings::new(2, 24.0, 1.5).unwrap();
    assert_eq!(StreamingSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["capacity"], 2);
    assert!(StreamingSettings::new(0, 24.0, 1.5).is_err());
    assert!(ProbeSource::new(9, Vec3::ZERO, 0.0).is_err());
}

#[test]
fn priority_cache_replays() {
    let mut first = ReflectionStreamRuntime::new(StreamingSettings::new(2, 24.0, 1.5).unwrap(), sources()).unwrap();
    let mut replay = ReflectionStreamRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(Vec3::ZERO, 1.0 / 60.0).unwrap(), replay.step(Vec3::ZERO, 1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.report()["resident"].as_array().unwrap().len() <= 2);
    assert!(first.step(Vec3::ZERO, 0.0).is_err());
    let near_resident = first.report()["resident"].clone();
    let far = first.step(Vec3::new(30.0, 0.0, 0.0), 1.0 / 60.0).unwrap();
    assert_ne!(far["resident"], near_resident);
}

#[test]
fn engine_exposes_reflection_streaming() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.reflection_stream_report()["capacity"], 2);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "refl-stream-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("refl-stream-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "refl-stream-game".to_string() }
}
