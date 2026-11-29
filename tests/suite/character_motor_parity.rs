//! Deterministic fixed-step character motor contracts.

use keystone as k;
use k::character_motor::{CapsuleCollider, CharacterMotor, CharacterState, CharacterTuning};
use k::math3d::Vec3;
use k::physics::AABB;

fn floor() -> Vec<AABB> {
    vec![AABB::new(Vec3::new(0.0, -1.0, 0.0), Vec3::new(10.0, 1.0, 10.0)).unwrap()]
}

fn motor() -> CharacterMotor {
    let mut motor = CharacterMotor::default();
    motor.set_state(CharacterState {
        position: Vec3::new(0.0, 0.9, 0.0), velocity: Vec3::ZERO,
        on_ground: true, coyote: 0.0, jump_buffered: 0.0, steps: 0,
    }).unwrap();
    motor
}

#[test]
fn tuning_and_collider_serialize() {
    let tuning = CharacterTuning::default();
    assert_eq!(CharacterTuning::from_json(&tuning.to_json()).unwrap(), tuning);
    assert_eq!(CapsuleCollider::from_json(&CapsuleCollider::default().to_json()).unwrap(),
        CapsuleCollider::default());
    assert!(CapsuleCollider::new(0.0, 1.8).is_err());
    let mut bad = tuning.clone();
    bad.jump_speed = f64::NAN;
    assert!(CharacterTuning::from_json(&bad.to_json()).is_err());
}

#[test]
fn jump_and_ground_detection_replay() {
    let mut first = motor();
    let mut replay = CharacterMotor::from_json(&first.to_json()).unwrap();
    let jumped = first.step(Vec3::ZERO, true, 1.0 / 60.0, &floor()).unwrap();
    assert_eq!(jumped["state"]["on_ground"], false);
    assert!(jumped["state"]["velocity_y"].as_f64().unwrap() > 0.0);
    assert_eq!(jumped, replay.step(Vec3::ZERO, true, 1.0 / 60.0, &floor()).unwrap());
    assert_eq!(first.step(Vec3::ZERO, true, 1.0 / 60.0, &floor()).unwrap(),
        replay.step(Vec3::ZERO, true, 1.0 / 60.0, &floor()).unwrap());
    for _ in 0..40 { first.step(Vec3::ZERO, false, 1.0 / 60.0, &floor()).unwrap(); }
    assert_eq!(first.state().on_ground, true);
    let falling = first.step(Vec3::ZERO, false, 1.0 / 60.0, &[]).unwrap();
    assert_eq!(falling["state"]["on_ground"], false);
}

#[test]
fn step_handling_and_capsule_extents() {
    let capsule = CapsuleCollider::new(0.4, 1.8).unwrap();
    assert_eq!(capsule.half_extents(), Vec3::new(0.4, 0.9, 0.4));
    let mut low = motor();
    let mut colliders = floor();
    colliders.push(AABB::new(Vec3::new(0.0, 0.1, 2.0), Vec3::new(1.0, 0.1, 1.0)).unwrap());
    for _ in 0..60 { low.step(Vec3::new(0.0, 0.0, 2.0), false, 1.0 / 60.0, &colliders).unwrap(); }
    assert!(low.state().position.z > 0.7);
    let mut tall = motor();
    let mut blockers = floor();
    blockers.push(AABB::new(Vec3::new(0.0, 1.0, 2.0), Vec3::new(1.0, 1.0, 1.0)).unwrap());
    for _ in 0..60 { tall.step(Vec3::new(0.0, 0.0, 2.0), false, 1.0 / 60.0, &blockers).unwrap(); }
    assert!(tall.state().position.z < 1.0);
}

#[test]
fn engine_exposes_character_motor() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.character_report()["steps"], 0);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "motor-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> { Ok(k::scene::Scene::new("motor-game")) }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "motor-game".to_string() }
}

