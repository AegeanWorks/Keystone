//! Deterministic screen-space ambient occlusion contracts.

use keystone as k;
use k::ambient_occlusion::{AoRuntime, AoSettings};

fn settings() -> AoSettings { AoSettings::new(64, 48, 2.0, 1.0, 0.0).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(AoSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["radius"], 2.0);
    assert!(AoSettings::new(0, 48, 0.25, 2.0, 0.6).is_err());
    assert!(AoSettings::new(64, 48, 0.25, -1.0, 0.6).is_err());
}

#[test]
fn occlusion_field_replays() {
    let mut first = AoRuntime::new(settings()).unwrap();
    let mut replay = AoRuntime::from_json(&first.to_json()).unwrap();
    let depth: Vec<f32> = (0..64 * 48).map(|i| (i % 9) as f32 / 8.0).collect();
    for _ in 0..3 {
        assert_eq!(first.step(&depth).unwrap(), replay.step(&depth).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.occlusion().len(), 64 * 48);
    assert!(first.occlusion().iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
    assert!(first.occlusion().iter().any(|v| *v > 0.0), "CPU AO must be nonzero");
    assert!(first.step(&[]).is_err());
}

#[test]
fn engine_exposes_ambient_occlusion() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ao_report()["radius"], 2.0);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_ao_radius_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut narrow = AoRuntime::new(settings()).unwrap();
    let mut wide = AoRuntime::new(AoSettings::new(64, 48, 0.25, 8.0, 0.6).unwrap()).unwrap();
    let depth: Vec<f32> = (0..64 * 48).map(|i| (i % 9) as f32 / 8.0).collect();
    narrow.step(&depth).unwrap();
    wide.step(&depth).unwrap();
    let pixels = device.render_ambient_occlusion(&narrow, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_ambient_occlusion(&narrow, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_ambient_occlusion(&wide, 64, 48).unwrap();
    assert_ne!(pixels, different, "AO radius must change occlusion pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ao-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("ao-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ao-game".to_string() }
}
