//! Deterministic rectangular area light contracts.

use keystone as k;
use k::area_light::{AreaLight, AreaLightRuntime, AreaLightSettings};

fn settings() -> AreaLightSettings { AreaLightSettings::new(64, 48, 8).unwrap() }

fn light(intensity: f64) -> AreaLight {
    AreaLight {
        id: 1,
        center: [0.5, 0.5, 1.0],
        normal: [0.0, 0.0, -1.0],
        tangent: [1.0, 0.0, 0.0],
        half_width: 0.25,
        half_height: 0.25,
        intensity,
    }
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(AreaLightSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["samples"], 8);
    assert!(AreaLightSettings::new(64, 48, 2).is_err());
}

#[test]
fn area_light_replays() {
    let mut first = AreaLightRuntime::new(settings()).unwrap();
    let mut replay = AreaLightRuntime::new(settings()).unwrap();
    first.add_light(light(2.0)).unwrap();
    replay.add_light(light(2.0)).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step().unwrap(), replay.step().unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.irradiance().len(), 64 * 48);
    assert!(first.irradiance().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.add_light(light(1.0)).is_err());
}

#[test]
fn engine_exposes_area_light() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.area_light_report()["samples"], 8);
}

#[test]
fn irradiance_scales_with_intensity() {
    let mut dim = AreaLightRuntime::new(settings()).unwrap();
    let mut bright = AreaLightRuntime::new(settings()).unwrap();
    dim.add_light(light(1.0)).unwrap();
    bright.add_light(light(2.0)).unwrap();
    dim.step().unwrap();
    bright.step().unwrap();
    assert_ne!(dim.irradiance(), bright.irradiance());
    let index = dim.irradiance().iter().enumerate()
        .find(|(_, value)| **value > 1e-3)
        .map(|(index, _)| index)
        .expect("at least one nonzero texel");
    let expected = 2.0 * dim.irradiance()[index];
    assert!((bright.irradiance()[index] - expected).abs() < 1e-4);
    let replayed = AreaLightRuntime::from_json(&bright.to_json()).unwrap();
    assert_eq!(replayed.irradiance(), bright.irradiance());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "area-light-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("area-light-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "area-light-game".to_string() }
}
