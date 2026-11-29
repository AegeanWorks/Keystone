//! Deterministic animation retargeting contracts.

use keystone as k;
use k::animation::{AnimationClip, Track};
use k::animation_retarget::{BoneMapping, RetargetProfile, RetargetRuntime};
use k::math3d::{Quat, Vec3};

fn clip() -> AnimationClip {
    AnimationClip::new(
        "walk",
        vec![("hips".to_string(), Track::vec(vec![0.0, 1.0],
            vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)]).unwrap())],
        vec![("hips".to_string(), Track::quat(vec![0.0, 1.0],
            vec![Quat::IDENTITY, Quat::IDENTITY]).unwrap())],
        vec![("hips".to_string(), Track::vec(vec![0.0, 1.0],
            vec![Vec3::ONE, Vec3::ONE]).unwrap())],
        vec![],
    ).unwrap()
}

fn profile(scale: f64) -> RetargetProfile {
    let mapping = BoneMapping::new("hips", "pelvis", scale, Quat::IDENTITY).unwrap();
    RetargetProfile::new("humanoid", vec![mapping]).unwrap()
}

#[test]
fn profiles_and_mappings_serialize() {
    let p = profile(2.0);
    assert_eq!(RetargetProfile::from_json(&p.to_json()).unwrap(), p);
    assert_eq!(p.report()["mappings"], 1);
    assert!(BoneMapping::new("", "pelvis", 1.0, Quat::IDENTITY).is_err());
    assert!(BoneMapping::new("hips", "pelvis", f64::NAN, Quat::IDENTITY).is_err());
    assert!(RetargetProfile::new("empty", Vec::new()).is_err());
}

#[test]
fn retarget_pose_is_deterministic_and_scaled() {
    let mut first = RetargetRuntime::new(profile(2.0), clip()).unwrap();
    let mut replay = RetargetRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..6 {
        assert_eq!(first.step(1.0 / 60.0).unwrap(), replay.step(1.0 / 60.0).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    let pose = first.pose();
    let target = pose.get("pelvis").unwrap();
    assert!(target.position.x > 0.0);
    assert_eq!(target.scale, Vec3::new(2.0, 2.0, 2.0));
    let mut unscaled = RetargetRuntime::new(profile(1.0), clip()).unwrap();
    let _ = unscaled.step(1.0 / 60.0).unwrap();
    assert!(target.position.x >= unscaled.pose()["pelvis"].position.x);
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_retarget_profile() {
    let mut engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.retarget_report()["mappings"], 1);
    assert_eq!(engine.retarget_report()["tick"], 0);
    engine.tick(None).unwrap();
    assert_eq!(engine.retarget_report()["tick"], 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "retarget-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("retarget-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "retarget-game".to_string() }
}

