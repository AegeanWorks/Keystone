//! Deterministic revolute spring and break-threshold contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, World};
use keystone::math3d::{Quat, Vec3};
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, Orientation, PhysicsBody, PhysicsReport, PhysicsSystem,
    RevoluteJoint, RevoluteSpring,
};

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::ZERO));
    world.insert_resource(SimulationStep(1.0 / 60.0));
    world.insert_resource(PhysicsReport::default());
    world
}

fn body(mass: f64) -> PhysicsBody {
    PhysicsBody::new(Collider::sphere(0.5).unwrap(), mass, 0.0).unwrap()
}

fn run(world: &mut World, steps: usize) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    for _ in 0..steps { schedule.run(world); }
}

fn drive_world(
    mass_a: f64,
    mass_b: f64,
    angle_b: f64,
    angular_b: f64,
    configure: impl FnOnce(RevoluteJoint) -> RevoluteJoint,
) -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::new(0.0, -5.0, 0.0)));
    world.insert(a, body(mass_a));
    world.insert(a, Orientation(Quat::IDENTITY));
    let b = world.spawn_with(Position(Vec3::new(0.0, 5.0, 0.0)));
    world.insert(b, body(mass_b));
    world.insert(b, Orientation(Quat::from_axis_angle(Vec3::UP, angle_b).unwrap()));
    world.insert(b, AngularVelocity(Vec3::UP * angular_b));
    let joint = configure(RevoluteJoint::new(
        b,
        Vec3::UP * 5.0,
        Vec3::UP * -5.0,
        Vec3::UP,
    ).unwrap());
    world.insert(a, joint);
    (world, a, b)
}

#[test]
fn spring_and_break_configuration_is_validated() {
    let other = World::new().spawn_with(Position(Vec3::ZERO));
    let base = RevoluteJoint::new(other, Vec3::ZERO, Vec3::ZERO, Vec3::UP).unwrap();
    assert!(base.with_spring(4.0, 1.0, 1.0, 1.0).is_err());
    assert!(base.with_spring(0.0, -1.0, 1.0, 1.0).is_err());
    assert!(base.with_spring(0.0, 1.0, -1.0, 1.0).is_err());
    assert!(base.with_spring(0.0, 1.0, 1.0, -1.0).is_err());
    assert!(base.with_spring(f64::NAN, 1.0, 1.0, 1.0).is_err());
    assert!(base.with_break_torque(-1.0).is_err());
    assert!(base.with_break_torque(f64::NAN).is_err());
    assert_eq!(base.spring, None);
    assert_eq!(base.break_torque, None);
    let configured = base.with_spring(0.25, 2.0, 0.5, 3.0).unwrap().with_break_torque(4.0).unwrap();
    assert_eq!(configured.spring, Some(RevoluteSpring {
        target_angle: 0.25,
        stiffness: 2.0,
        damping: 0.5,
        max_torque: 3.0,
    }));
    assert_eq!(configured.break_torque, Some(4.0));
}

#[test]
fn spring_pulls_relative_angle_toward_its_target() {
    let (mut world, _a, b) = drive_world(
        0.0,
        1.0,
        0.5,
        0.0,
        |joint| joint.with_spring(0.0, 10.0, 1.0, 100.0).unwrap(),
    );
    run(&mut world, 1);
    let expected = -5.0 / 60.0 / 0.1;
    assert!((world.get::<AngularVelocity>(b).unwrap().0.y - expected).abs() < 1e-9);
}

#[test]
fn spring_damping_opposes_relative_angular_velocity() {
    let (mut world, _a, b) = drive_world(
        0.0,
        1.0,
        0.0,
        2.0,
        |joint| joint.with_spring(0.0, 0.0, 1.0, 100.0).unwrap(),
    );
    run(&mut world, 1);
    let expected = 2.0 - 2.0 / 60.0 / 0.1;
    assert!((world.get::<AngularVelocity>(b).unwrap().0.y - expected).abs() < 1e-9);
}

#[test]
fn spring_torque_is_capped() {
    let (mut world, _a, b) = drive_world(
        0.0,
        1.0,
        0.5,
        0.0,
        |joint| joint.with_spring(0.0, 100.0, 0.0, 2.0).unwrap(),
    );
    run(&mut world, 1);
    let expected = -2.0 / 60.0 / 0.1;
    assert!((world.get::<AngularVelocity>(b).unwrap().0.y - expected).abs() < 1e-9);
}

#[test]
fn joint_breaks_before_applying_an_overthreshold_spring_impulse() {
    let (mut world, a, b) = drive_world(
        0.0,
        1.0,
        0.5,
        0.0,
        |joint| joint.with_spring(0.0, 10.0, 0.0, 100.0).unwrap().with_break_torque(1.0).unwrap(),
    );
    run(&mut world, 1);
    assert!(world.get::<RevoluteJoint>(a).is_none());
    assert_eq!(world.get::<AngularVelocity>(b).unwrap().0, Vec3::ZERO);
    assert_eq!(world.resource::<PhysicsReport>().unwrap().joints, 0);
}

#[test]
fn joint_remains_intact_below_the_break_threshold() {
    let (mut world, a, _b) = drive_world(
        0.0,
        1.0,
        0.5,
        0.0,
        |joint| joint.with_spring(0.0, 10.0, 0.0, 100.0).unwrap().with_break_torque(10.0).unwrap(),
    );
    run(&mut world, 1);
    assert!(world.get::<RevoluteJoint>(a).is_some());
    assert_eq!(world.resource::<PhysicsReport>().unwrap().joints, 1);
}

#[test]
fn motor_load_can_break_the_joint() {
    let (mut world, a, b) = drive_world(
        0.0,
        1.0,
        0.0,
        0.0,
        |joint| joint.with_motor(2.0, 100.0).unwrap().with_break_torque(0.5).unwrap(),
    );
    run(&mut world, 1);
    assert!(world.get::<RevoluteJoint>(a).is_none());
    assert_eq!(world.get::<AngularVelocity>(b).unwrap().0, Vec3::ZERO);
}

#[test]
fn spring_and_break_solution_is_deterministic() {
    let (mut first, a1, b1) = drive_world(
        1.0,
        1.0,
        0.5,
        0.0,
        |joint| joint.with_spring(0.0, 10.0, 1.0, 100.0).unwrap().with_break_torque(1.0).unwrap(),
    );
    let (mut second, a2, b2) = drive_world(
        1.0,
        1.0,
        0.5,
        0.0,
        |joint| joint.with_spring(0.0, 10.0, 1.0, 100.0).unwrap().with_break_torque(1.0).unwrap(),
    );
    run(&mut first, 10);
    run(&mut second, 10);
    assert_eq!(first.get::<RevoluteJoint>(a1), second.get::<RevoluteJoint>(a2));
    assert_eq!(first.get::<AngularVelocity>(b1), second.get::<AngularVelocity>(b2));
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
}
