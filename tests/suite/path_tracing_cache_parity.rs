//! Deterministic CPU path-tracing radiance cache contracts.

use keystone as k;
use k::path_tracing_cache::{TraceRuntime, TraceSettings};

fn settings() -> TraceSettings { TraceSettings::new(32, 24, 4, 0xC0FFEE, 3).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(TraceSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["samples"], 4);
    assert!(TraceSettings::new(32, 24, 0, 0xC0FFEE, 3).is_err());
}

#[test]
fn path_trace_replays() {
    let mut first = TraceRuntime::new(settings()).unwrap();
    let mut replay = TraceRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), replay.step().unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.radiance().len(), 32 * 24);
    assert!(first.radiance().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
}

#[test]
fn engine_exposes_path_tracing_cache() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.path_trace_report()["samples"], 4);
}

#[test]
fn seed_changes_radiance() {
    let mut a = TraceRuntime::new(settings()).unwrap();
    let mut b = TraceRuntime::new(
        TraceSettings::new(32, 24, 4, 0xC0FFEF, 3).unwrap()).unwrap();
    a.step().unwrap();
    b.step().unwrap();
    assert_ne!(a.radiance(), b.radiance(), "seed must change radiance");
    let replay_a = TraceRuntime::from_json(&a.to_json()).unwrap();
    let replay_b = TraceRuntime::from_json(&b.to_json()).unwrap();
    assert_eq!(replay_a.radiance(), a.radiance());
    assert_eq!(replay_b.radiance(), b.radiance());
    let mean = a.report()["mean_radiance"].as_f64().unwrap();
    assert!(mean >= 0.0 && mean <= 1.0);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "path-trace-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("path-trace-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "path-trace-game".to_string() }
}
