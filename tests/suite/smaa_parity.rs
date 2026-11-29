//! Deterministic subpixel morphological anti-aliasing contracts.

use keystone as k;
use k::smaa::{SmaaRuntime, SmaaSettings};

fn settings() -> SmaaSettings { SmaaSettings::new(64, 48, 0.2, 4).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(SmaaSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["threshold"], 0.2);
    assert!(SmaaSettings::new(0, 48, 0.2, 4).is_err());
    assert!(SmaaSettings::new(64, 48, -0.2, 4).is_err());
}

#[test]
fn edge_field_replays() {
    let mut first = SmaaRuntime::new(settings()).unwrap();
    let mut replay = SmaaRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(0.3).unwrap(), replay.step(0.3).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.edges().len(), 64 * 48);
    assert!(first.edges().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.step(f64::NAN).is_err());
    let strict = SmaaRuntime::new(SmaaSettings::new(64, 48, 0.8, 4).unwrap()).unwrap();
    assert_ne!(first.edges(), strict.edges());
}

#[test]
fn engine_exposes_smaa() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.smaa_report()["threshold"], 0.2);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_smaa_threshold_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let a = SmaaRuntime::new(settings()).unwrap();
    let b = SmaaRuntime::new(SmaaSettings::new(64, 48, 0.8, 4).unwrap()).unwrap();
    let pixels = device.render_smaa(&a, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_smaa(&a, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_smaa(&b, 64, 48).unwrap();
    assert_ne!(pixels, different, "SMAA threshold must change pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "smaa-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("smaa-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "smaa-game".to_string() }
}
