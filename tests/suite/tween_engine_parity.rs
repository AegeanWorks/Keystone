//! Deterministic tween engine parity contracts.

use keystone as k;
use k::tween_engine::{Easing, Tween, TweenRuntime, TweenSettings};

fn settings() -> TweenSettings { TweenSettings::new(32, 64).unwrap() }

fn tween(id: u32, easing: Easing) -> Tween {
    Tween { id, from: 0.0, to: 10.0, duration: 1.0, elapsed: 0.0, easing }
}

#[test]
fn settings_round_trip() {
    let config = settings();
    assert_eq!(config.report()["max_tweens"], 32);
    assert_eq!(config.report()["max_events"], 64);
    assert_eq!(TweenSettings::from_json(&config.to_json()).unwrap(), config);
    assert!(TweenSettings::new(0, 1).is_err());
    assert!(TweenSettings::new(1, 0).is_err());
}

#[test]
fn runtimes_are_deterministic() {
    let mut first = TweenRuntime::new(settings());
    let mut second = TweenRuntime::new(settings());
    for runtime in [&mut first, &mut second] {
        runtime.add(tween(7, Easing::QuadInOut)).unwrap();
        runtime.add(tween(3, Easing::CubicOut)).unwrap();
        for _ in 0..3 {
            runtime.step(0.25).unwrap();
        }
    }
    assert_eq!(first.tweens()[0].id, 3);
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.to_json()["tick"], 3);
    assert!(first.step(0.0).is_err());
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_tween_engine() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.tween_report()["max_tweens"], 32);
    engine.tick(None).unwrap();
    assert_eq!(engine.tween_report()["max_tweens"], 32);
}

#[test]
fn easings_are_distinct_and_completion_replays() {
    let easings = [
        Easing::Linear,
        Easing::QuadIn,
        Easing::QuadOut,
        Easing::QuadInOut,
        Easing::CubicOut,
    ];
    let values: Vec<f64> = easings.iter().map(|easing| {
        let mut runtime = TweenRuntime::new(TweenSettings::new(2, 8).unwrap());
        runtime.add(tween(1, *easing)).unwrap();
        runtime.step(0.25).unwrap();
        runtime.value(1).unwrap()
    }).collect();
    for (index, value) in values.iter().enumerate() {
        assert!(value.is_finite());
        for other in &values[index + 1..] {
            assert_ne!(value, other, "easings must be distinct at t=0.25");
        }
    }

    let mut runtime = TweenRuntime::new(TweenSettings::new(2, 8).unwrap());
    runtime.add(tween(1, Easing::QuadOut)).unwrap();
    for _ in 0..4 {
        runtime.step(0.25).unwrap();
    }
    assert_eq!(runtime.report()["tick"], 4);
    assert_eq!(runtime.report()["active"], 0);
    assert_eq!(runtime.value(1).unwrap(), 10.0);
    assert_eq!(runtime.events().len(), 1);
    // Events carry the tick on which the completing step began (pre-increment),
    // matching the cooldown manager's event convention.
    assert_eq!(runtime.events()[0].tick, 3);
    assert_eq!(runtime.events()[0].kind, "complete");
    assert_eq!(runtime.events()[0].value, 10.0);
    runtime.step(0.25).unwrap();
    assert_eq!(runtime.events().len(), 1, "completion must fire once");
    assert!(runtime.add(tween(1, Easing::Linear)).is_err());
    assert!(runtime.value(9).is_err());

    let mut replay = TweenRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.settings(), runtime.settings());
    assert_eq!(replay.tweens(), runtime.tweens());
    assert_eq!(replay.events(), runtime.events());
    assert_eq!(replay.report(), runtime.report());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert_eq!(replay.step(0.25).unwrap(), runtime.step(0.25).unwrap());
    assert_eq!(replay.to_json(), runtime.to_json());
    assert!(TweenRuntime::from_json(&serde_json::json!({"schema": 2})).is_err());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "tween-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("tween-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "tween-game".to_string() }
}
