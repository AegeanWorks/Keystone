//! Deterministic CPU-only motion matching contracts and engine exposure.

use keystone as k;
use k::motion_matching::{MotionMatchRuntime, MotionMatchSettings, MotionSample};
use serde_json::json;

fn settings() -> MotionMatchSettings {
    MotionMatchSettings::new(64, 3, vec![1.0, 1.0, 1.0]).unwrap()
}

fn sample(id: u32, clip: &str, features: [f64; 3]) -> MotionSample {
    MotionSample { id, clip: clip.to_string(), time: 0.0, features: features.to_vec() }
}

#[test]
fn settings_round_trip_and_validation() {
    let configured = MotionMatchSettings::new(64, 2, vec![1.0, 0.5, 0.25]).unwrap();
    let encoded = configured.to_json();
    assert_eq!(MotionMatchSettings::from_json(&encoded).unwrap(), configured);
    assert_eq!(MotionMatchSettings::from_json(&encoded).unwrap().report(), configured.report());
    assert_eq!(configured.report()["max_samples"], 64);
    assert_eq!(configured.report()["top_k"], 2);
    assert_eq!(configured.report()["features"], json!([1.0, 0.5, 0.25]));
    assert!(MotionMatchSettings::new(64, 0, vec![1.0]).is_err());
    assert!(MotionMatchSettings::new(0, 1, vec![1.0]).is_err());
    assert!(MotionMatchSettings::new(64, 1, vec![]).is_err());
    assert!(MotionMatchSettings::new(64, 1, vec![f64::NAN]).is_err());
    assert!(MotionMatchSettings::new(64, 1, vec![-1.0]).is_err());
}

#[test]
fn motion_match_replays() {
    let mut first = MotionMatchRuntime::new(settings());
    let mut second = MotionMatchRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.add_sample(sample(3, "idle", [0.0, 0.0, 0.0])).unwrap();
        runtime.add_sample(sample(7, "run", [1.0, 1.0, 1.0])).unwrap();
        for _ in 0..3 {
            assert_eq!(runtime.query(&[0.9, 0.9, 0.9]).unwrap(),
                runtime.query(&[0.9, 0.9, 0.9]).unwrap());
        }
    }
    let ranked = first.query(&[0.9, 0.9, 0.9]).unwrap();
    assert_eq!(ranked[0].sample_id, 7);
    assert_eq!(ranked[0].clip, "run");
    assert_eq!(ranked, second.query(&[0.9, 0.9, 0.9]).unwrap());
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), second.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.tick(), 3);
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert!(first.step(0.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_motion_matching() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.motion_match_report()["max_samples"], 64);
}

#[test]
fn weights_and_ties_are_deterministic() {
    let mut runtime = MotionMatchRuntime::new(MotionMatchSettings::new(8, 3, vec![1.0, 0.0, 0.0]).unwrap());
    for (id, features) in [(9, [0.5, 0.5, 0.0]), (5, [1.0, 0.0, 0.0]), (2, [0.0, 1.0, 0.0])] {
        runtime.add_sample(sample(id, "clip", features)).unwrap();
    }
    assert_eq!(runtime.query(&[1.0, 1.0, 0.0]).unwrap()[0].sample_id, 5);

    let mut reweighted = MotionMatchRuntime::new(MotionMatchSettings::new(8, 3, vec![0.0, 1.0, 0.0]).unwrap());
    for (id, features) in [(9, [0.5, 0.5, 0.0]), (5, [1.0, 0.0, 0.0]), (2, [0.0, 1.0, 0.0])] {
        reweighted.add_sample(sample(id, "clip", features)).unwrap();
    }
    assert_eq!(reweighted.query(&[1.0, 1.0, 0.0]).unwrap()[0].sample_id, 2);

    let mut tied = MotionMatchRuntime::new(settings());
    for (id, features) in [(9, [0.5, 0.5, 0.0]), (4, [0.5, 0.5, 0.0]), (5, [1.0, 0.0, 0.0])] {
        tied.add_sample(sample(id, "clip", features)).unwrap();
    }
    let ranked = tied.query(&[0.5, 0.5, 0.0]).unwrap();
    assert_eq!(ranked[0].sample_id, 4);
    assert_eq!(ranked[1].sample_id, 9);
    let mut reversed = MotionMatchRuntime::new(settings());
    for (id, features) in [(5, [1.0, 0.0, 0.0]), (4, [0.5, 0.5, 0.0]), (9, [0.5, 0.5, 0.0])] {
        reversed.add_sample(sample(id, "clip", features)).unwrap();
    }
    assert_eq!(reversed.query(&[0.5, 0.5, 0.0]).unwrap(), ranked);
    assert_eq!(reversed.samples(), tied.samples());

    let replayed = MotionMatchRuntime::from_json(&tied.to_json()).unwrap();
    assert_eq!(replayed, tied);
    assert_eq!(replayed.query(&[0.5, 0.5, 0.0]).unwrap(), ranked);
    assert_eq!(MotionMatchRuntime::from_json(&tied.to_json()).unwrap().report(), tied.report());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "motion-match-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("motion-match-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "motion-match-game".to_string() }
}
