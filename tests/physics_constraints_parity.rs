//! Deterministic contact-friction and revolute-joint contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, Velocity, World};
use keystone::math3d::Vec3;
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, PhysicsBody, PhysicsReport, PhysicsSystem, RevoluteJoint,
};

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::ZERO));
    world.insert_resource(SimulationStep(0.0));
    world.insert_resource(PhysicsReport::default());
    world
}

fn body(mass: f64, friction: f64) -> PhysicsBody {
    PhysicsBody::new(Collider::sphere(0.5).unwrap(), mass, 0.0)
        .unwrap().with_friction(friction).unwrap()
}

fn run(world: &mut World, steps: usize) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    for _ in 0..steps { schedule.run(world); }
}

fn friction_world(friction: f64, tangent_speed: f64) -> World {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, Velocity(Vec3::new(1.0, tangent_speed, 0.0)));
    world.insert(a, body(1.0, friction));
    let b = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
    world.insert(b, Velocity(Vec3::new(-1.0, 0.0, 0.0)));
    world.insert(b, body(1.0, friction));
    world
}

#[test]
fn friction_removes_tangential_relative_velocity_at_contact() {
    let mut frictionless = friction_world(0.0, 1.0);
    let mut friction = friction_world(1.0, 1.0);
    run(&mut frictionless, 1);
    run(&mut friction, 1);
    let velocities: Vec<_> = friction.query::<Velocity>().into_iter().map(|(_, v)| v.0).collect();
    assert!((velocities[0].y - velocities[1].y).abs() < 1e-9,
            "friction must cancel tangential slip: {velocities:?}");
    assert!(velocities.iter().all(|velocity| velocity.x.abs() < 1e-9));

    let mut dry = friction_world(0.0, 1.0);
    run(&mut dry, 1);
    let velocities: Vec<_> = dry.query::<Velocity>().into_iter().map(|(_, v)| v.0).collect();
    assert!((velocities[0].y - velocities[1].y).abs() > 0.9);
}

#[test]
fn friction_is_coulomb_limited_and_never_injects_energy() {
    let mut world = friction_world(0.01, 10.0);
    run(&mut world, 1);
    let velocities: Vec<_> = world.query::<Velocity>().into_iter().map(|(_, v)| v.0).collect();
    let slip = (velocities[0].y - velocities[1].y).abs();
    assert!(slip < 10.0 && slip > 9.9,
            "mu=0.01 must cap the tangent impulse: slip={slip}");
    let before = 1.0_f64 * (1.0_f64.powi(2) + 10.0_f64.powi(2))
        + 1.0_f64 * ((-1.0_f64).powi(2));
    let after = velocities.iter().map(|v| v.length_squared()).sum::<f64>();
    assert!(after <= before + 1e-9, "friction cannot add kinetic energy");
}

#[test]
fn friction_validation_rejects_non_finite_and_out_of_range_values() {
    for invalid in [-0.01, 1.01, f64::NAN, f64::INFINITY] {
        assert!(body(1.0, 0.0).with_friction(invalid).is_err());
    }
}

fn joint_world(mass_a: f64, mass_b: f64) -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, body(mass_a, 0.0));
    let b = world.spawn_with(Position(Vec3::new(1.2, 0.0, 0.0)));
    world.insert(b, body(mass_b, 0.0));
    let joint = RevoluteJoint::new(
        b,
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(-0.5, 0.0, 0.0),
        Vec3::UP,
    ).unwrap();
    world.insert(a, joint);
    (world, a, b)
}

#[test]
fn revolute_joint_converges_both_anchors_without_moving_a_static_body() {
    let (mut dynamic_world, a, b) = joint_world(1.0, 1.0);
    run(&mut dynamic_world, 60);
    let anchor_a = dynamic_world.get::<Position>(a).unwrap().0 + Vec3::new(0.5, 0.0, 0.0);
    let anchor_b = dynamic_world.get::<Position>(b).unwrap().0 - Vec3::new(0.5, 0.0, 0.0);
    assert!((anchor_a - anchor_b).length() < 1e-6, "joint anchors must converge");
    assert_eq!(dynamic_world.resource::<PhysicsReport>().unwrap().joints, 60);

    let (mut static_world, a, b) = joint_world(0.0, 1.0);
    run(&mut static_world, 60);
    assert_eq!(static_world.get::<Position>(a).unwrap().0, Vec3::ZERO);
    let anchor_a = static_world.get::<Position>(a).unwrap().0 + Vec3::new(0.5, 0.0, 0.0);
    let anchor_b = static_world.get::<Position>(b).unwrap().0 - Vec3::new(0.5, 0.0, 0.0);
    assert!((anchor_a - anchor_b).length() < 1e-6);
}

#[test]
fn revolute_joint_cancels_relative_anchor_velocity() {
    let (mut world, a, b) = joint_world(1.0, 1.0);
    world.insert(a, Velocity(Vec3::new(2.0, 1.0, 0.0)));
    world.insert(b, Velocity(Vec3::new(-1.0, 0.5, 0.0)));
    run(&mut world, 1);
    let relative = world.get::<Velocity>(b).unwrap().0 - world.get::<Velocity>(a).unwrap().0;
    assert!(relative.length() < 1e-9, "joint must lock relative anchor translation: {relative:?}");
}

#[test]
fn revolute_joint_preserves_only_axial_angular_velocity() {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, body(1.0, 0.0));
    world.insert(a, AngularVelocity(Vec3::new(1.0, 2.0, 0.0)));
    let b = world.spawn_with(Position(Vec3::new(0.5, 0.0, 0.0)));
    world.insert(b, body(1.0, 0.0));
    world.insert(b, AngularVelocity(Vec3::new(-1.0, 4.0, 0.0)));
    world.insert(a, RevoluteJoint::new(
        b, Vec3::ZERO, Vec3::ZERO, Vec3::UP,
    ).unwrap());
    run(&mut world, 1);
    for entity in [a, b] {
        let angular = world.get::<AngularVelocity>(entity).unwrap().0;
        assert!(angular.x.abs() < 1e-9 && angular.z.abs() < 1e-9, "{angular:?}");
    }
    assert_eq!(world.get::<AngularVelocity>(a).unwrap().0.y, 2.0);
    assert_eq!(world.get::<AngularVelocity>(b).unwrap().0.y, 4.0);
}

#[test]
fn revolute_joint_solution_is_deterministic() {
    let (mut first, a1, b1) = joint_world(1.0, 1.0);
    let (mut second, a2, b2) = joint_world(1.0, 1.0);
    first.insert(a1, Velocity(Vec3::new(1.0, 2.0, 3.0)));
    second.insert(a2, Velocity(Vec3::new(1.0, 2.0, 3.0)));
    run(&mut first, 30);
    run(&mut second, 30);
    assert_eq!(first.get::<Position>(a1), Some(&Position(first.get::<Position>(a2).unwrap().0)));
    assert_eq!(first.get::<Position>(b1), Some(&Position(first.get::<Position>(b2).unwrap().0)));
    assert_eq!(first.get::<Velocity>(a1), Some(&Velocity(first.get::<Velocity>(a2).unwrap().0)));
    assert_eq!(first.get::<Velocity>(b1), Some(&Velocity(first.get::<Velocity>(b2).unwrap().0)));
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
    assert_eq!(first.resource::<PhysicsReport>().unwrap().joints, 30);
}

#[test]
fn revolute_joint_validation_rejects_zero_axis_and_non_finite_anchors() {
    let other = World::new().spawn_with(Position(Vec3::ZERO));
    assert!(RevoluteJoint::new(other, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO).is_err());
    assert!(RevoluteJoint::new(
        other, Vec3::new(f64::NAN, 0.0, 0.0), Vec3::ZERO, Vec3::UP,
    ).is_err());
}
