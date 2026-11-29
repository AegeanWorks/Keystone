//! Deterministic filmic tone mapping contracts.

use keystone as k;
use k::tone_mapping::{ToneCurve, ToneRuntime, ToneSettings};

fn settings() -> ToneSettings { ToneSettings::new(256, 1.0, 1.0, 2.2, ToneCurve::Filmic).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(ToneSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["curve"], "filmic");
    assert_eq!(ToneCurve::from_str("aces").unwrap(), ToneCurve::Aces);
    assert!(ToneSettings::new(0, 1.0, 1.0, 2.2, ToneCurve::Filmic).is_err());
    assert!(ToneSettings::new(256, -1.0, 1.0, 2.2, ToneCurve::Filmic).is_err());
}

#[test]
fn lut_replays_deterministically() {
    let mut first = ToneRuntime::new(settings()).unwrap();
    let mut replay = ToneRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(1.5).unwrap(), replay.step(1.5).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.lut().len(), 256);
    assert!(first.lut().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.lut().windows(2).all(|w| w[1] >= w[0]));
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_tone_mapping() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.tone_report()["curve"], "filmic");
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_tone_exposure_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut dim = ToneRuntime::new(settings()).unwrap();
    let mut bright = ToneRuntime::new(settings()).unwrap();
    dim.step(0.25).unwrap();
    bright.step(4.0).unwrap();
    let pixels = device.render_tone_mapping(&dim, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_tone_mapping(&dim, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_tone_mapping(&bright, 64, 48).unwrap();
    assert_ne!(pixels, different, "exposure must change tone-mapped pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "tone-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("tone-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "tone-game".to_string() }
}
