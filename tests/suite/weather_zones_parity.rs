//! Deterministic weather-zone blending contracts (CPU-only, no GPU path).

use keystone as k;
use k::weather_zones::{WeatherRuntime, WeatherSettings, WeatherZone};
use serde_json::{json, Value};

fn settings() -> WeatherSettings { WeatherSettings::new(16, 0.5).unwrap() }

fn add_zones(runtime: &mut WeatherRuntime) {
    runtime.add(WeatherZone {
        id: 1, x: 0.0, y: 0.0, z: 0.0, radius: 5.0, rain: 0.2, wind: 0.3,
    }).unwrap();
    runtime.add(WeatherZone {
        id: 2, x: 2.0, y: 0.0, z: 0.0, radius: 2.0, rain: 0.8, wind: 0.7,
    }).unwrap();
}

#[test]
fn settings_round_trip() {
    let s = settings();
    assert_eq!(WeatherSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.to_json()["max_zones"], 16);
    assert_eq!(s.to_json()["blend"], 0.5);
    assert_eq!(s.report()["max_zones"], 16);
    assert_eq!(s.report()["blend"], 0.5);
    assert!(WeatherSettings::new(16, f64::NAN).is_err());
    assert!(WeatherSettings::new(0, 0.5).is_err());
}

#[test]
fn two_runtimes_replay() {
    let mut first = WeatherRuntime::new(settings()).unwrap();
    let mut replay = WeatherRuntime::new(settings()).unwrap();
    add_zones(&mut first);
    add_zones(&mut replay);

    for _ in 0..3 {
        first.sample(0.0, 0.0, 0.0).unwrap();
        let expected = first.step(0.25).unwrap();
        replay.sample(0.0, 0.0, 0.0).unwrap();
        assert_eq!(replay.step(0.25).unwrap(), expected);
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.to_json(), replay.to_json());
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.step(-1.0).is_err());
}

#[test]
fn engine_exposes_weather_zones() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.weather_report()["max_zones"], 16);
}

#[test]
fn zone_containment_and_blend_replay() {
    let mut runtime = WeatherRuntime::new(WeatherSettings::new(16, 0.25).unwrap()).unwrap();
    runtime.add(WeatherZone {
        id: 5, x: 1.0, y: 2.0, z: 3.0, radius: 2.0, rain: 0.9, wind: 0.8,
    }).unwrap();
    runtime.add(WeatherZone {
        id: 9, x: 10.0, y: 10.0, z: 10.0, radius: 1.0, rain: 0.1, wind: 0.1,
    }).unwrap();

    // A point inside zone 5 and a point inside no zone at all.
    runtime.sample(1.5, 2.0, 3.0).unwrap();
    let partial = runtime.rain();
    runtime.sample(100.0, 100.0, 100.0).unwrap();
    assert!(runtime.rain() < partial, "empty space blends toward zero");

    // Repeated samples inside zone 5 converge on its rain/wind values.
    for _ in 0..40 {
        runtime.sample(1.0, 2.0, 3.0).unwrap();
    }
    assert!((runtime.rain() - 0.9).abs() < 0.05);
    assert!((runtime.wind() - 0.8).abs() < 0.05);
    assert_eq!(runtime.zones().len(), 2);

    // A JSON round-trip continues identically.
    let mut replay = WeatherRuntime::from_json(&runtime.to_json()).unwrap();
    assert_eq!(replay.to_json(), runtime.to_json());
    for _ in 0..5 {
        runtime.sample(1.0, 2.0, 3.0).unwrap();
        let expected = runtime.step(0.5).unwrap();
        replay.sample(1.0, 2.0, 3.0).unwrap();
        assert_eq!(replay.step(0.5).unwrap(), expected);
    }
    assert_eq!(runtime.report(), replay.report());
    assert_eq!(runtime.to_json(), replay.to_json());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "weather-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("weather-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> Value { json!({}) }
    fn actions(&self) -> Value { json!({ "axes": [] }) }
    fn status(&self) -> String { "weather-game".to_string() }
}
