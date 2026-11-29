//! Deterministic chromatic aberration contracts.

use keystone as k;
use k::chromatic_aberration::{ChromaticRuntime, ChromaticSettings};

fn settings() -> ChromaticSettings { ChromaticSettings::new(64, 48, 0.5, true).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(ChromaticSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["strength"], 0.5);
    assert!(ChromaticSettings::new(0, 48, 0.5, true).is_err());
    assert!(ChromaticSettings::new(64, 48, -0.5, true).is_err());
}

#[test]
fn offset_field_replays() {
    let mut first = ChromaticRuntime::new(settings()).unwrap();
    let mut replay = ChromaticRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.8).unwrap(), replay.step(0.8).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.offsets().len(), 64 * 48);
    assert!(first.offsets().iter().all(|v| v.0.is_finite() && v.1.is_finite()));
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_chromatic_aberration() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.chromatic_report()["strength"], 0.5);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_chromatic_strength_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut weak = ChromaticRuntime::new(settings()).unwrap();
    let mut strong = ChromaticRuntime::new(settings()).unwrap();
    weak.step(0.05).unwrap();
    strong.step(2.5).unwrap();
    let pixels = device.render_chromatic_aberration(&weak, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_chromatic_aberration(&weak, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_chromatic_aberration(&strong, 64, 48).unwrap();
    assert_ne!(pixels, different, "aberration strength must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "chromatic-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("chromatic-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "chromatic-game".to_string() }
}
