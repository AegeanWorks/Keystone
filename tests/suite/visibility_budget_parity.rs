//! Parity tests for the deterministic, CPU-only visibility budget scheduler.

use keystone as k;
use k::visibility_budget::{VisibilityCandidate, VisibilityRuntime, VisibilitySettings};
use serde_json::{json, Value};

fn settings() -> VisibilitySettings {
    VisibilitySettings::new(8, 64, 0.2).unwrap()
}

fn candidate(id: u64, distance: f64, score: f64) -> VisibilityCandidate {
    VisibilityCandidate { id, distance, score }
}

#[test]
fn settings_round_trip() {
    let original = settings();
    assert_eq!(original.report()["budget"], 8);
    assert_eq!(original.report()["max_candidates"], 64);
    assert_eq!(original.report()["hysteresis"].as_f64().unwrap(), 0.2);
    assert_eq!(VisibilitySettings::from_json(&original.to_json()).unwrap(), original);
    assert!(VisibilitySettings::new(0, 64, 0.2).is_err());
    assert!(VisibilitySettings::new(8, 0, 0.2).is_err());
    assert!(VisibilitySettings::new(8, 64, 1.5).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = VisibilityRuntime::new(settings());
    let mut second = VisibilityRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.submit(candidate(1, 10.0, 0.9)).unwrap();
        runtime.submit(candidate(2, 20.0, 0.8)).unwrap();
        runtime.submit(candidate(3, 30.0, 0.7)).unwrap();
        assert_eq!(runtime.step(1.0 / 60.0).unwrap()["tick"], 1);
        runtime.submit(candidate(4, 40.0, 0.6)).unwrap();
        assert_eq!(runtime.step(1.0 / 60.0).unwrap()["tick"], 2);
        runtime.step(1.0 / 60.0).unwrap();
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert!(first.submit(candidate(5, f64::NAN, 0.5)).is_err(),
        "non-finite distance must be rejected");
    assert!(first.step(f64::NAN).is_err(), "non-finite dt must be rejected");
}

#[test]
fn engine_exposes_visibility_budget() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.visibility_report()["budget"], 8);
    engine.tick(None).unwrap();
    assert_eq!(engine.visibility_report()["budget"], 8);
}

#[test]
fn hysteresis_keeps_prior_selection() {
    let mut runtime = VisibilityRuntime::new(
        VisibilitySettings::new(2, 64, 0.5).unwrap());
    runtime.submit(candidate(1, 1.0, 0.9)).unwrap();
    runtime.submit(candidate(2, 2.0, 0.8)).unwrap();
    runtime.submit(candidate(3, 3.0, 0.7)).unwrap();
    runtime.step(1.0 / 60.0).unwrap();
    assert_eq!(runtime.selected(), &[1u64, 2], "top two by (-score, distance, id)");

    // Replay the state with candidate 3 scoring higher than candidate 2, but
    // with the prior selection preserved. The 0.5 hysteresis bonus keeps
    // candidate 2 selected: effective(2)=0.3+0.5=0.8 > effective(3)=0.7.
    let mut state = runtime.to_json();
    if let Some(items) = state.get_mut("candidates").and_then(Value::as_array_mut) {
        for item in items.iter_mut() {
            match item["id"].as_u64() {
                Some(2) => { item["score"] = json!(0.3); }
                Some(3) => { item["score"] = json!(0.7); }
                _ => {}
            }
        }
    }
    let mut replayed = VisibilityRuntime::from_json(&state).unwrap();
    replayed.step(1.0 / 60.0).unwrap();
    assert!(replayed.selected().contains(&2),
        "hysteresis must keep the previously selected candidate");
    assert_eq!(replayed.selected(), &[1u64, 2]);

    // Independent JSON replays of the same state stay identical.
    let left = VisibilityRuntime::from_json(&runtime.to_json()).unwrap();
    let right = VisibilityRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(left.report(), right.report());
    assert_eq!(left.to_json(), right.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "visibility-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("visibility-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "visibility-game".to_string() }
}
