//! Deterministic revolute motor and angular-limit contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, World};
use keystone::math3d::{Quat, Vec3};
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, Orientation, PhysicsBody, PhysicsReport, PhysicsSystem,
    RevoluteJoint, RevoluteLimits, RevoluteMotor,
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

fn relative_angle(world: &World, a: keystone::ecs::Entity, b: keystone::ecs::Entity) -> f64 {
    let qa = world.get::<Orientation>(a).unwrap().0;
    let qb = world.get::<Orientation>(b).unwrap().0;
    let relative = qa.conjugate() * qb;
    let projection = relative.x * Vec3::UP.x + relative.y * Vec3::UP.y + relative.z * Vec3::UP.z;
    let mut angle = 2.0 * projection.atan2(relative.w);
    if angle > std::f64::consts::PI { angle -= 2.0 * std::f64::consts::PI; }
    if angle < -std::f64::consts::PI { angle += 2.0 * std::f64::consts::PI; }
    angle
}

#[test]
fn motor_and_limit_configuration_is_validated() {
    let other = World::new().spawn_with(Position(Vec3::ZERO));
    let base = RevoluteJoint::new(other, Vec3::ZERO, Vec3::ZERO, Vec3::UP).unwrap();
    assert!(base.with_motor(f64::NAN, 1.0).is_err());
    assert!(base.with_motor(1.0, -1.0).is_err());
    assert!(base.with_limits(1.0, -1.0).is_err());
    assert!(base.with_limits(-4.0, 1.0).is_err());
    assert!(base.with_limits(-1.0, 4.0).is_err());
    assert_eq!(base.motor, None);
    assert_eq!(base.limits, None);
    let configured = base.with_motor(1.5, 2.5).unwrap().with_limits(-0.25, 0.75).unwrap();
    assert_eq!(configured.motor, Some(RevoluteMotor { target_velocity: 1.5, max_torque: 2.5 }));
    assert_eq!(configured.limits, Some(RevoluteLimits { min: -0.25, max: 0.75 }));
}

#[test]
fn motor_reaches_relative_target_with_sufficient_torque() {
    let (mut world, a, b) = drive_world(
        0.0,
        1.0,
        0.0,
        0.0,
        |joint| joint.with_motor(2.0, 100.0).unwrap(),
    );
    run(&mut world, 1);
    assert!(world.get::<AngularVelocity>(a).is_none());
    assert!((world.get::<AngularVelocity>(b).unwrap().0.y - 2.0).abs() < 1e-9);
}

#[test]
fn motor_impulse_is_capped_by_torque_times_fixed_step() {
    let (mut world, _a, b) = drive_world(
        0.0,
        1.0,
        0.0,
        0.0,
        |joint| joint.with_motor(2.0, 0.1).unwrap(),
    );
    run(&mut world, 1);
    let expected = 0.1 / 60.0 / 0.1;
    assert!((world.get::<AngularVelocity>(b).unwrap().0.y - expected).abs() < 1e-9);
}

#[test]
fn motor_shares_relative_speed_between_two_dynamic_bodies() {
    let (mut world, a, b) = drive_world(
        1.0,
        1.0,
        0.0,
        0.0,
        |joint| joint.with_motor(2.0, 100.0).unwrap(),
    );
    run(&mut world, 1);
    let angular_a = world.get::<AngularVelocity>(a).unwrap().0;
    let angular_b = world.get::<AngularVelocity>(b).unwrap().0;
    assert!((angular_a.y + 1.0).abs() < 1e-9);
    assert!((angular_b.y - 1.0).abs() < 1e-9);
}

#[test]
fn upper_limit_recovers_from_outside_the_range() {
    let (mut world, a, b) = drive_world(
        0.0,
        1.0,
        2.0,
        0.0,
        |joint| joint.with_limits(-0.5, 0.5).unwrap(),
    );
    run(&mut world, 1);
    assert!(world.get::<AngularVelocity>(b).unwrap().0.y < 0.0);
    run(&mut world, 30);
    assert!(relative_angle(&world, a, b) <= 0.5 + 1e-9);
}

#[test]
fn lower_limit_recovers_from_outside_the_range() {
    let (mut world, a, b) = drive_world(
        0.0,
        1.0,
        -2.0,
        0.0,
        |joint| joint.with_limits(-0.5, 0.5).unwrap(),
    );
    run(&mut world, 30);
    assert!(relative_angle(&world, a, b) >= -0.5 - 1e-9);
}

#[test]
fn limit_cancels_outward_speed_and_overrides_the_motor_at_the_boundary() {
    let (mut world, _a, b) = drive_world(
        0.0,
        1.0,
        0.5 - 1.0 / 60.0,
        1.0,
        |joint| joint.with_limits(-0.5, 0.5).unwrap().with_motor(2.0, 100.0).unwrap(),
    );
    run(&mut world, 1);
    assert_eq!(world.get::<AngularVelocity>(b).unwrap().0, Vec3::ZERO);
}

#[test]
fn motor_and_limit_solution_is_deterministic() {
    let (mut first, a1, b1) = drive_world(
        1.0,
        1.0,
        2.0,
        0.0,
        |joint| joint.with_limits(-0.5, 0.5).unwrap().with_motor(1.0, 2.0).unwrap(),
    );
    let (mut second, a2, b2) = drive_world(
        1.0,
        1.0,
        2.0,
        0.0,
        |joint| joint.with_limits(-0.5, 0.5).unwrap().with_motor(1.0, 2.0).unwrap(),
    );
    run(&mut first, 30);
    run(&mut second, 30);
    assert_eq!(first.get::<Orientation>(a1), second.get::<Orientation>(a2));
    assert_eq!(first.get::<Orientation>(b1), second.get::<Orientation>(b2));
    assert_eq!(first.get::<AngularVelocity>(a1), second.get::<AngularVelocity>(a2));
    assert_eq!(first.get::<AngularVelocity>(b1), second.get::<AngularVelocity>(b2));
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
}
