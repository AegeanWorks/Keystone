//! Deterministic ragdoll joint contracts from the Wave 7 physics report (CPU only).

use keystone as k;
use k::ragdoll::{RagdollBone, RagdollJointKind, RagdollRuntime, RagdollSettings};

fn settings() -> RagdollSettings {
    RagdollSettings::new(0.2, 9.8, 1.0).unwrap()
}

fn bone(id: u32, name: &str, parent: Option<u32>, x: f64) -> RagdollBone {
    RagdollBone {
        id,
        name: name.to_string(),
        parent,
        x, y: 0.0, z: 0.0,
        vx: 0.0, vy: 0.0, vz: 0.0,
        mass: 1.0,
        joint: RagdollJointKind::Ball,
        stiffness: 1.0,
        damping: 0.1,
    }
}

fn two_bone_runtime(config: RagdollSettings) -> RagdollRuntime {
    let mut runtime = RagdollRuntime::new(config);
    runtime.add_bone(bone(1, "root", None, 0.0)).unwrap();
    runtime.add_bone(bone(2, "limb", Some(1), 0.5)).unwrap();
    runtime
}

fn separation(runtime: &RagdollRuntime) -> f64 {
    let bones = runtime.bones();
    let (parent, child) = (&bones[0], &bones[1]);
    let dx = child.x - parent.x;
    let dy = child.y - parent.y;
    let dz = child.z - parent.z;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[test]
fn settings_serialize_and_validate() {
    let config = settings();
    assert_eq!(RagdollSettings::from_json(&config.to_json()).unwrap(), config);
    assert_eq!(config.to_json()["beta"], 0.2);
    assert_eq!(config.report()["beta"], 0.2);
    assert_eq!(config.report()["gravity"], 9.8);
    assert!(RagdollSettings::new(1.5, 9.8, 1.0).is_err());
    assert_eq!(RagdollJointKind::Ball.as_str(), "ball");
    assert_eq!(RagdollJointKind::from_str("hinge").unwrap(), RagdollJointKind::Hinge);
    assert!(RagdollJointKind::from_str("socket").is_err());
}

#[test]
fn ragdoll_replays() {
    let mut first = two_bone_runtime(settings());
    let mut replay = RagdollRuntime::from_json(&first.to_json()).unwrap();
    for _ in 0..3 {
        let dt = 1.0 / 60.0;
        assert_eq!(first.step(dt).unwrap(), replay.step(dt).unwrap());
    }
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.report()["tick"], 3);
    assert_eq!(first.bones().len(), 2);
    for joint in first.bones() {
        for value in [
            joint.x, joint.y, joint.z, joint.vx, joint.vy, joint.vz,
            joint.mass, joint.stiffness, joint.damping,
        ] {
            assert!(value.is_finite());
        }
    }
    assert!(first.step(f64::NAN).is_err());
    assert!(first.step(0.0).is_err());
}

#[test]
fn engine_exposes_ragdoll() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.ragdoll_report()["beta"], 0.2);
}

#[test]
fn constraints_reduce_separation_and_preserve_order() {
    let initial = separation(&two_bone_runtime(settings()));
    let mut stepped = two_bone_runtime(settings());
    for _ in 0..3 {
        stepped.step(1.0 / 60.0).unwrap();
    }
    assert!(separation(&stepped) < initial);
    assert_eq!(stepped.bones()[0].id, 1);
    assert_eq!(stepped.bones()[1].id, 2);

    // Siblings added in reverse id order still solve in the same sorted order,
    // and a JSON document whose bone array is reversed replays identically.
    let mut reversed = RagdollRuntime::new(settings());
    reversed.add_bone(bone(1, "root", None, 0.0)).unwrap();
    reversed.add_bone(bone(3, "limb-b", Some(1), 0.5)).unwrap();
    reversed.add_bone(bone(2, "limb-a", Some(1), 0.5)).unwrap();
    let mut ordered = RagdollRuntime::new(settings());
    ordered.add_bone(bone(1, "root", None, 0.0)).unwrap();
    ordered.add_bone(bone(2, "limb-a", Some(1), 0.5)).unwrap();
    ordered.add_bone(bone(3, "limb-b", Some(1), 0.5)).unwrap();
    for _ in 0..3 {
        assert_eq!(
            ordered.step(1.0 / 60.0).unwrap(),
            reversed.step(1.0 / 60.0).unwrap(),
        );
    }
    assert_eq!(reversed.bones(), ordered.bones());

    let mut document = reversed.to_json();
    document["bones"].as_array_mut().unwrap().reverse();
    let restored = RagdollRuntime::from_json(&document).unwrap();
    assert_eq!(restored.bones(), reversed.bones());
    assert_eq!(restored.report(), reversed.report());

    let mut stronger_gravity = two_bone_runtime(
        RagdollSettings::new(0.2, 20.0, 1.0).unwrap(),
    );
    for _ in 0..3 {
        stronger_gravity.step(1.0 / 60.0).unwrap();
    }
    assert_ne!(stronger_gravity.report()["energy"], stepped.report()["energy"]);
}


#[test]
fn joint_kind_and_stiffness_affect_constraint() {
    let make = |joint: RagdollJointKind, stiffness: f64| {
        let mut runtime = RagdollRuntime::new(RagdollSettings::new(0.2, 9.8, 1.0).unwrap());
        runtime.add_bone(RagdollBone { id: 1, name: "root".into(), parent: None,
            x: 0.0, y: 0.0, z: 0.0, vx: 0.0, vy: 0.0, vz: 0.0, mass: 1.0,
            joint: RagdollJointKind::Ball, stiffness: 1.0, damping: 0.0 }).unwrap();
        runtime.add_bone(RagdollBone { id: 2, name: "child".into(), parent: Some(1),
            x: 0.5, y: 0.0, z: 0.0, vx: 0.0, vy: 0.0, vz: 0.0, mass: 1.0,
            joint, stiffness, damping: 0.0 }).unwrap();
        runtime.step(1.0 / 60.0).unwrap();
        runtime.bones()[1].x
    };
    let ball = make(RagdollJointKind::Ball, 1.0);
    let hinge = make(RagdollJointKind::Hinge, 1.0);
    let soft = make(RagdollJointKind::Ball, 0.0);
    assert!((ball - hinge).abs() > 1e-9, "ball and hinge must constrain differently");
    assert!((ball - soft).abs() > 1e-9, "stiffness must affect the constraint");
    let mut bad = RagdollRuntime::new(RagdollSettings::new(0.2, 9.8, 1.0).unwrap());
    assert!(bad.add_bone(RagdollBone { id: 1, name: "root".into(), parent: None,
        x: 0.0, y: 0.0, z: 0.0, vx: 0.0, vy: 0.0, vz: 0.0, mass: 1.0,
        joint: RagdollJointKind::Ball, stiffness: 1.0, damping: 2.0 }).is_err());
}
struct TestGame;

impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "ragdoll-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("ragdoll-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "ragdoll-game".to_string() }
}
