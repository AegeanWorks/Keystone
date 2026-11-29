//! Deterministic CPU-only fluid-field contracts.

use keystone as k;
use k::fluid_field::{FluidRuntime, FluidSettings};

fn settings() -> FluidSettings {
    FluidSettings::new(16, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0).unwrap()
}

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(FluidSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["particle_count"], 16);
    assert!(FluidSettings::new(1, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0).is_err());
}

#[test]
fn fluid_replays() {
    let mut first = FluidRuntime::new(settings()).unwrap();
    let mut replay = FluidRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.0 / 120.0).unwrap(), replay.step(1.0 / 120.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.particles().len(), 16);
    assert!(first.particles().iter().all(|p| p.x.is_finite() && p.y.is_finite()
        && p.vx.is_finite() && p.vy.is_finite() && p.density.is_finite()));
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(1.0).is_err());
}

#[test]
fn engine_exposes_fluid() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.fluid_report()["particle_count"], 16);
}

#[test]
fn viscosity_reduces_energy_and_bounds_hold() {
    let low = settings();
    let high = FluidSettings::new(16, 0.5, 1.0, 0.9, 9.8, 0.01, 4.0).unwrap();
    let mut a = FluidRuntime::new(low).unwrap();
    let mut b = FluidRuntime::new(high).unwrap();
    for _ in 0..60 {
        a.step(1.0 / 120.0).unwrap();
        b.step(1.0 / 120.0).unwrap();
    }
    let low_energy = a.report()["energy"].as_f64().unwrap();
    let high_energy = b.report()["energy"].as_f64().unwrap();
    assert!(low_energy > high_energy,
        "higher viscosity must dissipate energy: {} vs {}", low_energy, high_energy);

    for particle in a.particles().iter().chain(b.particles().iter()) {
        assert!(particle.x >= 0.0 && particle.x <= 4.0);
        assert!(particle.y >= 0.0 && particle.y <= 4.0);
    }

    let mut replay = FluidRuntime::from_json(&b.to_json()).unwrap();
    assert_eq!(replay.to_json(), b.to_json());
    let next = b.step(1.0 / 120.0).unwrap();
    assert_eq!(next, replay.step(1.0 / 120.0).unwrap());
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "fluid-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("fluid-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "fluid-game".to_string() }
}
