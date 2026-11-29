//! Deterministic day/weather director contracts (CPU-only, no GPU path).

use keystone as k;
use k::day_cycle::{DayCycleRuntime, DayCycleSettings};
use serde_json::{json, Value};

#[test]
fn settings_serialize_and_validate() {
    let settings = DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, 40.0).unwrap();
    let restored = DayCycleSettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(restored.to_json(), settings.to_json());
    assert_eq!(restored.report(), settings.report());
    assert_eq!(settings.report()["sunrise"], 0.25);
    assert_eq!(settings.report()["sunset"], 0.75);
    assert_eq!(settings.report()["cycle_seconds"], 120.0);

    assert!(DayCycleSettings::new(120.0, 0.8, 0.2, 5.0, 1.2, 40.0).is_err());
    assert!(DayCycleSettings::new(120.0, 0.25, 0.75, 0.0, 1.2, 40.0).is_err());
    assert!(DayCycleSettings::from_json(&json!({"cycle_seconds": 0.0})).is_err());
}

#[test]
fn day_cycle_replays() {
    let mut first =
        DayCycleRuntime::new(DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, 40.0).unwrap())
            .unwrap();
    assert_eq!(first.time(), 0.0);
    assert_eq!(first.report()["tick"], 0);
    assert_eq!(first.report()["phase"], 0.0);

    let mut replay = DayCycleRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(10.0).unwrap(), replay.step(10.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.sample(), replay.sample());

    let sample = first.sample();
    for value in [
        sample.phase,
        sample.daylight,
        sample.wind_weight,
        sample.cloud_weight,
        sample.fog_weight,
    ] {
        assert!(value.is_finite());
        assert!((0.0..=1.0).contains(&value));
    }
    assert!(sample.sun_elevation.is_finite());
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.step(-1.0).is_err());
}

#[test]
fn engine_exposes_day_cycle() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.day_cycle_report()["phase"], 0.0);
    assert_eq!(engine.day_cycle_report()["tick"], 0);
}

#[test]
fn two_cycle_sweep_is_bounded_and_replayable() {
    let settings = DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, 40.0).unwrap();
    let mut runtime = DayCycleRuntime::new(settings).unwrap();
    let mut previous_phase = runtime.sample().phase;
    let mut wrapped = false;
    let mut brightest = (f64::NEG_INFINITY, 0.0);
    let mut midnight_daylight = f64::INFINITY;
    let mut noon_daylight = f64::NEG_INFINITY;
    let mut replay: Option<DayCycleRuntime> = None;

    for index in 0..480 {
        let report = runtime.step(0.5).unwrap();
        let sample = runtime.sample();
        let phase = report["phase"].as_f64().unwrap();
        let daylight = report["daylight"].as_f64().unwrap();

        assert_eq!(phase, sample.phase);
        assert_eq!(daylight, sample.daylight);
        for value in [
            phase,
            daylight,
            sample.wind_weight,
            sample.cloud_weight,
            sample.fog_weight,
        ] {
            assert!(value.is_finite());
            assert!((0.0..=1.0).contains(&value));
        }
        assert!(sample.sun_elevation.is_finite());
        assert!(sample.sun_elevation >= -1.2000001 && sample.sun_elevation <= 1.2000001);
        if phase < previous_phase {
            wrapped = true;
        }
        previous_phase = phase;
        if daylight > brightest.0 {
            brightest = (daylight, phase);
        }
        if phase == 0.0 {
            midnight_daylight = midnight_daylight.min(daylight);
        }
        if (phase - 0.5).abs() < 1e-12 {
            noon_daylight = noon_daylight.max(daylight);
        }

        if index == 239 {
            assert_eq!(runtime.time(), 120.0);
            let restored = DayCycleRuntime::from_json(&runtime.to_json()).unwrap();
            assert_eq!(restored.report(), report);
            replay = Some(restored);
        } else if index >= 240 {
            assert_eq!(replay.as_mut().unwrap().step(0.5).unwrap(), report);
        }
    }

    assert!(wrapped, "phase must wrap at the cycle boundary");
    assert_eq!(runtime.time(), 240.0);
    assert!(brightest.0 > 0.9);
    assert!(brightest.1 >= 0.25 && brightest.1 < 0.75, "daylight peaks in the day half");
    assert!(noon_daylight > 0.9);
    assert!(midnight_daylight < 0.01, "daylight troughs at night");
    assert_eq!(replay.as_ref().unwrap().sample(), runtime.sample());
    assert_eq!(replay.as_ref().unwrap().report(), runtime.report());

    let final_state = runtime.to_json();
    let mut final_replay = DayCycleRuntime::from_json(&final_state).unwrap();
    assert_eq!(final_replay.report(), runtime.report());
    for dt in [1.25, 2.5, 7.75] {
        let expected = runtime.step(dt).unwrap();
        assert_eq!(final_replay.step(dt).unwrap(), expected);
    }
    assert_eq!(final_replay.to_json(), runtime.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "day-cycle-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("day-cycle-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> Value { json!({}) }
    fn actions(&self) -> Value { json!({"axes": []}) }
    fn status(&self) -> String { "day-cycle-game".to_string() }
}
