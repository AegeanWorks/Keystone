//! Deterministic two-bone IK contracts and animation/engine wiring.

use keystone as k;
use k::animation::{AnimationClip, Track};
use k::animation_state::{AnimationState, AnimationStateMachine};
use k::ik::{solve_two_bone, BoneChain, JointLimits, LimbIkConstraint};
use k::math3d::Vec3;
use k::scene::Transform;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn close(a: f64, b: f64) -> bool { (a - b).abs() < 1e-9 }
fn vec_close(a: Vec3, b: Vec3) -> bool { (a - b).length() < 1e-9 }

fn constraint() -> LimbIkConstraint {
    LimbIkConstraint::new(
        "hip", "knee", "foot", Vec3::new(0.0, 2.0, 0.0), Vec3::RIGHT,
        BoneChain::new(1.0, 1.0).unwrap(), JointLimits::full(),
    ).unwrap()
}

#[test]
fn law_of_cosines_solve_preserves_bone_lengths() {
    let chain = BoneChain::new(1.0, 1.0).unwrap();
    let target = Vec3::new(2.0_f64.sqrt(), 0.0, 0.0);
    let solution = solve_two_bone(chain, Vec3::ZERO, target, Vec3::UP, JointLimits::full()).unwrap();
    assert!(!solution.reach_clamped && !solution.limit_clamped);
    let diagonal = 2.0_f64.sqrt() / 2.0;
    assert!(vec_close(solution.joint, Vec3::new(diagonal, diagonal, 0.0)));
    assert!(vec_close(solution.end, target));
    assert!(close(solution.bend, std::f64::consts::FRAC_PI_2));
    assert!(close(solution.joint.length(), 1.0));
    assert!(close((solution.end - solution.joint).length(), 1.0));
}

#[test]
fn pole_vector_selects_the_bend_plane_deterministically() {
    let chain = BoneChain::new(1.0, 1.0).unwrap();
    let target = Vec3::new(1.5, 0.0, 0.0);
    let above = solve_two_bone(chain, Vec3::ZERO, target, Vec3::UP, JointLimits::full()).unwrap();
    let below = solve_two_bone(chain, Vec3::ZERO, target, -Vec3::UP, JointLimits::full()).unwrap();
    assert!(above.joint.y > 0.0 && below.joint.y < 0.0);
    assert_eq!(above, solve_two_bone(chain, Vec3::ZERO, target, Vec3::UP, JointLimits::full()).unwrap());
    let collinear = solve_two_bone(chain, Vec3::ZERO, target, Vec3::RIGHT, JointLimits::full()).unwrap();
    assert!(collinear.joint.x.is_finite() && collinear.joint.y.is_finite() && collinear.joint.z.is_finite());
    assert_eq!(collinear, solve_two_bone(chain, Vec3::ZERO, target, Vec3::RIGHT, JointLimits::full()).unwrap());
}

#[test]
fn reach_clamping_keeps_segment_lengths_exact() {
    let chain = BoneChain::new(1.0, 1.0).unwrap();
    let far = solve_two_bone(chain, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::UP, JointLimits::full()).unwrap();
    assert!(far.reach_clamped);
    assert!(vec_close(far.end, Vec3::new(2.0, 0.0, 0.0)));
    assert!(close(far.bend, std::f64::consts::PI));
    assert!(close(far.joint.length(), 1.0));
    assert!(close((far.end - far.joint).length(), 1.0));

    let short = BoneChain::new(1.0, 0.5).unwrap();
    let near = solve_two_bone(short, Vec3::ZERO, Vec3::new(0.01, 0.0, 0.0), Vec3::UP, JointLimits::full()).unwrap();
    assert!(near.reach_clamped && close(near.distance, 0.5));
    assert!(close(near.joint.length(), 1.0));
    assert!(close((near.end - near.joint).length(), 0.5));
    assert!(close(near.bend, 0.0));

    let zero = solve_two_bone(chain, Vec3::ZERO, Vec3::ZERO, Vec3::UP, JointLimits::full()).unwrap();
    assert!(zero.joint.x.is_finite() && zero.end.x.is_finite());
    assert!(vec_close(zero.end, Vec3::ZERO));
}

#[test]
fn joint_limits_clamp_the_bend_angle() {
    let chain = BoneChain::new(1.0, 1.0).unwrap();
    let target = Vec3::new(2.0_f64.sqrt(), 0.0, 0.0);
    let limits = JointLimits::new(0.0, std::f64::consts::FRAC_PI_4).unwrap();
    let solved = solve_two_bone(chain, Vec3::ZERO, target, Vec3::UP, limits).unwrap();
    assert!(solved.limit_clamped);
    assert!(close(solved.bend, std::f64::consts::FRAC_PI_4));
    let expected = (2.0 - 2.0 * std::f64::consts::FRAC_PI_4.cos()).sqrt();
    assert!(close(solved.distance, expected));
    assert!(close(solved.joint.length(), 1.0));
    assert!(close((solved.end - solved.joint).length(), 1.0));
}

#[test]
fn invalid_ik_inputs_are_rejected() {
    assert!(BoneChain::new(0.0, 1.0).is_err());
    assert!(BoneChain::new(1.0, -1.0).is_err());
    assert!(BoneChain::new(f64::NAN, 1.0).is_err());
    assert!(JointLimits::new(std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_4).is_err());
    assert!(JointLimits::new(-0.1, 1.0).is_err());
    assert!(JointLimits::new(0.0, 4.0).is_err());
    let chain = BoneChain::new(1.0, 1.0).unwrap();
    assert!(solve_two_bone(chain, Vec3::new(f64::NAN, 0.0, 0.0), Vec3::ZERO, Vec3::UP, JointLimits::full()).is_err());
    assert!(solve_two_bone(chain, Vec3::ZERO, Vec3::ZERO, Vec3::new(f64::INFINITY, 0.0, 0.0), JointLimits::full()).is_err());
    assert!(LimbIkConstraint::new(" ", "knee", "foot", Vec3::ZERO, Vec3::UP, chain, JointLimits::full()).is_err());
}

#[test]
fn constraint_rewrites_pose_with_bone_positions_and_rotations() {
    let mut pose = BTreeMap::new();
    pose.insert("hip".to_string(), Transform::with_position(Vec3::ZERO).unwrap());
    pose.insert("knee".to_string(), Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap());
    pose.insert("foot".to_string(), Transform::with_position(Vec3::new(2.0, 0.0, 0.0)).unwrap());
    let before = pose["foot"].position;
    let solution = constraint().apply(&mut pose).unwrap();
    assert_ne!(before, pose["foot"].position);
    assert_eq!(pose["knee"].position, solution.joint);
    assert_eq!(pose["foot"].position, solution.end);
    let upper = pose["hip"].rotation.rotate(Vec3::RIGHT).unwrap();
    let lower = pose["knee"].rotation.rotate(Vec3::RIGHT).unwrap();
    assert!(vec_close(upper, solution.joint.normalized()));
    assert!(vec_close(lower, (solution.end - solution.joint).normalized()));
}

fn static_clip() -> AnimationClip {
    let track = |position: Vec3| Track::vec(vec![0.0, 1.0], vec![position, position]).unwrap();
    AnimationClip::new(
        "limb",
        vec![
            ("hip".to_string(), track(Vec3::ZERO)),
            ("knee".to_string(), track(Vec3::new(1.0, 0.0, 0.0))),
            ("foot".to_string(), track(Vec3::new(2.0, 0.0, 0.0))),
        ],
        vec![], vec![], vec![],
    ).unwrap()
}

#[test]
fn animation_state_machine_applies_ik_constraints_after_sampling() {
    let state = AnimationState::new("idle", static_clip()).unwrap();
    let mut machine = AnimationStateMachine::new(vec![state], vec![], BTreeMap::new(), None).unwrap();
    machine.ik_constraints.push(constraint());
    let pose = machine.advance(0.1).unwrap();
    assert!(vec_close(pose["foot"].position, Vec3::new(0.0, 2.0, 0.0)));
    assert_eq!(machine.report()["ik"]["constraints"], 1);
    assert_eq!(machine.ik_reports.len(), 1);
}

struct LimbGame;
impl k::plugin::GameModule for LimbGame {
    fn name(&self) -> &str { "limb-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        let mut scene = k::scene::Scene::new("limb-scene");
        for (name, position) in [
            ("hip", Vec3::ZERO), ("knee", Vec3::new(1.0, 0.0, 0.0)),
            ("foot", Vec3::new(2.0, 0.0, 0.0)),
        ] {
            let node = k::scene::Node::new(name).with_transform(Transform::with_position(position).unwrap());
            scene.add(node).unwrap();
        }
        Ok(scene)
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> Value { json!({}) }
    fn actions(&self) -> Value { json!({"axes": []}) }
    fn status(&self) -> String { "limb-game".to_string() }
}

#[test]
fn engine_solves_limb_ik_from_scene_nodes() {
    let engine = k::engine::Engine::new(LimbGame, None).unwrap();
    let report = engine.solve_limb_ik(&constraint()).unwrap();
    assert!((report["bend"].as_f64().unwrap() - std::f64::consts::PI).abs() < 1e-6);
    assert_eq!(report["root"], "hip");
    assert_eq!(report["tip"], "foot");
    assert_eq!(report["reach_clamped"], false);
}
