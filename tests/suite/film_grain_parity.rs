//! Deterministic film grain contracts.

use keystone as k;
use k::film_grain::{GrainRuntime, GrainSettings};

fn settings() -> GrainSettings { GrainSettings::new(64, 48, 0.3, true, 7).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(GrainSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["seed"], 7);
    assert!(GrainSettings::new(0, 48, 0.3, true, 7).is_err());
    assert!(GrainSettings::new(64, 48, -0.3, true, 7).is_err());
}

#[test]
fn noise_field_replays() {
    let mut first = GrainRuntime::new(settings()).unwrap();
    let mut replay = GrainRuntime::from_json(&first.to_json()).unwrap();
    for seed in [3u64, 11, 29] {
        assert_eq!(first.step(seed).unwrap(), replay.step(seed).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.noise().len(), 64 * 48);
    assert!(first.noise().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    let other = GrainRuntime::new(GrainSettings::new(64, 48, 0.3, true, 8).unwrap()).unwrap();
    assert_ne!(first.noise(), other.noise());
}

#[test]
fn engine_exposes_film_grain() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.grain_report()["seed"], 7);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_grain_seed_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut first = GrainRuntime::new(settings()).unwrap();
    let mut other = GrainRuntime::new(settings()).unwrap();
    first.step(7).unwrap();
    other.step(99).unwrap();
    let pixels = device.render_film_grain(&first, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_film_grain(&first, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_film_grain(&other, 64, 48).unwrap();
    assert_ne!(pixels, different, "grain seed must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "grain-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("grain-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "grain-game".to_string() }
}
