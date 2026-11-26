//! Deterministic body-orientation and world-space revolute-joint contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, World};
use keystone::math3d::{Quat, Vec3};
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, Orientation, PhysicsBody, PhysicsReport, PhysicsSystem,
    RevoluteJoint,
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

#[test]
fn orientation_integrates_angular_velocity_and_stays_deterministic() {
    let mut first = world();
    let a = first.spawn_with(Position(Vec3::ZERO));
    first.insert(a, body(1.0));
    first.insert(a, Orientation(Quat::IDENTITY));
    first.insert(a, AngularVelocity(Vec3::UP * std::f64::consts::PI));
    let mut second = world();
    let b = second.spawn_with(Position(Vec3::ZERO));
    second.insert(b, body(1.0));
    second.insert(b, Orientation(Quat::IDENTITY));
    second.insert(b, AngularVelocity(Vec3::UP * std::f64::consts::PI));
    run(&mut first, 30);
    run(&mut second, 30);
    assert_eq!(first.get::<Orientation>(a), Some(&Orientation(first.get::<Orientation>(b).unwrap().0)));
    let rotated = first.get::<Orientation>(a).unwrap().0.rotate(Vec3::RIGHT).unwrap();
    assert!(rotated.x.abs() < 1e-9 && (rotated.z + 1.0).abs() < 1e-9, "{rotated:?}");
}

#[test]
fn static_bodies_and_zero_spin_do_not_change_orientation() {
    let mut world = world();
    let dynamic = world.spawn_with(Position(Vec3::ZERO));
    world.insert(dynamic, body(1.0));
    world.insert(dynamic, Orientation(Quat::IDENTITY));
    let static_body = world.spawn_with(Position(Vec3::ZERO));
    world.insert(static_body, body(0.0));
    world.insert(static_body, Orientation(Quat::IDENTITY));
    world.insert(static_body, AngularVelocity(Vec3::UP));
    run(&mut world, 10);
    assert_eq!(world.get::<Orientation>(dynamic).unwrap().0, Quat::IDENTITY);
    assert_eq!(world.get::<Orientation>(static_body).unwrap().0, Quat::IDENTITY);
}

#[test]
fn revolute_anchor_uses_each_bodys_world_orientation() {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, body(1.0));
    world.insert(a, Orientation(Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap()));
    let b = world.spawn_with(Position(Vec3::new(0.0, 0.0, -1.0)));
    world.insert(b, body(1.0));
    world.insert(b, Orientation(Quat::IDENTITY));
    world.insert(a, RevoluteJoint::new(b, Vec3::RIGHT, Vec3::ZERO, Vec3::UP).unwrap());
    run(&mut world, 1);
    assert!((world.get::<Position>(a).unwrap().0 - Vec3::ZERO).length() < 1e-9);
    assert!((world.get::<Position>(b).unwrap().0 - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-9);
    assert_eq!(world.resource::<PhysicsReport>().unwrap().joints, 1);
}

#[test]
fn revolute_axis_rotates_with_body_a() {
    let mut world = world();
    world.insert_resource(SimulationStep(0.0));
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, body(1.0));
    world.insert(a, Orientation(Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap()));
    world.insert(a, AngularVelocity(Vec3::new(0.0, 0.0, -2.0)));
    let b = world.spawn_with(Position(Vec3::new(0.5, 0.0, 0.0)));
    world.insert(b, body(1.0));
    world.insert(b, Orientation(Quat::IDENTITY));
    world.insert(b, AngularVelocity(Vec3::new(0.0, 0.0, -4.0)));
    world.insert(a, RevoluteJoint::new(b, Vec3::ZERO, Vec3::ZERO, Vec3::RIGHT).unwrap());
    run(&mut world, 1);
    for entity in [a, b] {
        let angular = world.get::<AngularVelocity>(entity).unwrap().0;
        assert!(angular.x.abs() < 1e-9 && angular.y.abs() < 1e-9, "{angular:?}");
    }
    assert_eq!(world.get::<AngularVelocity>(a).unwrap().0.z, -2.0);
    assert_eq!(world.get::<AngularVelocity>(b).unwrap().0.z, -4.0);
}

#[test]
fn invalid_orientation_is_not_integrated_or_used_by_joints() {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, body(1.0));
    world.insert(a, Orientation(Quat::new(0.0, 0.0, 0.0, 0.0)));
    world.insert(a, AngularVelocity(Vec3::UP));
    let b = world.spawn_with(Position(Vec3::new(1.2, 0.0, 0.0)));
    world.insert(b, body(1.0));
    world.insert(b, Orientation(Quat::IDENTITY));
    world.insert(a, RevoluteJoint::new(
        b, Vec3::new(0.5, 0.0, 0.0), Vec3::new(-0.5, 0.0, 0.0), Vec3::UP,
    ).unwrap());
    run(&mut world, 1);
    assert_eq!(world.get::<Orientation>(a).unwrap().0, Quat::new(0.0, 0.0, 0.0, 0.0));
    assert_eq!(world.resource::<PhysicsReport>().unwrap().joints, 0);
}
