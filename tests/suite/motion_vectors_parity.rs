//! Deterministic screen-space motion vector contracts.

use keystone as k;
use k::math3d::Vec3;
use k::motion_vectors::{MotionFieldRuntime, MotionVectorSettings};

fn settings() -> MotionVectorSettings { MotionVectorSettings::new(64, 48, 0.5, 1.0).unwrap() }

#[test]
fn settings_serialize_and_validate() {
    let s = settings();
    assert_eq!(MotionVectorSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["width"], 64);
    assert!(MotionVectorSettings::new(0, 48, 0.5, 1.0).is_err());
    assert!(MotionVectorSettings::new(64, 48, f64::NAN, 1.0).is_err());
}

#[test]
fn velocity_field_replays() {
    let mut first = MotionFieldRuntime::new(settings()).unwrap();
    let mut replay = MotionFieldRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        assert_eq!(first.step(Vec3::new(0.1, 0.0, 0.0)).unwrap(), replay.step(Vec3::new(0.1, 0.0, 0.0)).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.vectors().len(), 64 * 48);
    assert!(first.vectors().iter().all(|v| v.0.is_finite() && v.1.is_finite()));
    assert!(first.step(Vec3::new(f64::NAN, 0.0, 0.0)).is_err());
}

#[test]
fn engine_exposes_motion_vectors() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.motion_vector_report()["width"], 64);
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_motion_vectors_change_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut still = MotionFieldRuntime::new(settings()).unwrap();
    let mut moving = MotionFieldRuntime::new(settings()).unwrap();
    still.step(Vec3::ZERO).unwrap();
    moving.step(Vec3::new(1.0, 0.5, 0.0)).unwrap();
    let pixels = device.render_motion_vectors(&still, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!(pixels, device.render_motion_vectors(&still, 64, 48).unwrap());
    assert!(pixels.iter().any(|v| *v > 0));
    let different = device.render_motion_vectors(&moving, 64, 48).unwrap();
    assert_ne!(pixels, different, "camera motion must change motion-vector pixels");
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "motion-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("motion-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "motion-game".to_string() }
}
