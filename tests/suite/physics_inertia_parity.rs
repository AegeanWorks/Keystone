//! Shape-derived rigid-body inertia and anisotropic hinge contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, World};
use keystone::math3d::{Quat, Vec3};
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, Orientation, PhysicsBody, PhysicsReport, PhysicsSystem,
    RevoluteJoint,
};

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

fn box_body(mass: f64) -> PhysicsBody {
    PhysicsBody::new(Collider::box_(Vec3::new(1.0, 2.0, 3.0)).unwrap(), mass, 0.0).unwrap()
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::ZERO));
    world.insert_resource(SimulationStep(0.0));
    world.insert_resource(PhysicsReport::default());
    world
}

fn run(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    schedule.run(world);
}

fn hinge_world() -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, box_body(1.0));
    world.insert(a, Orientation(Quat::IDENTITY));
    world.insert(a, AngularVelocity(Vec3::new(1.0, 2.0, 3.0)));
    let b = world.spawn_with(Position(Vec3::new(10.0, 0.0, 0.0)));
    world.insert(b, box_body(1.0));
    world.insert(b, Orientation(Quat::IDENTITY));
    world.insert(b, AngularVelocity(Vec3::new(-3.0, 4.0, -5.0)));
    world.insert(a, RevoluteJoint::new(b, Vec3::ZERO, Vec3::ZERO, Vec3::UP).unwrap());
    (world, a, b)
}

#[test]
fn sphere_inertia_is_isotropic_and_matches_the_solid_sphere_formula() {
    let body = PhysicsBody::new(Collider::sphere(3.0).unwrap(), 2.0, 0.0).unwrap();
    let inertia = body.local_inertia().unwrap();
    assert!(close(inertia.x, 7.2));
    assert!(close(inertia.y, 7.2));
    assert!(close(inertia.z, 7.2));
}

#[test]
fn box_inertia_matches_the_solid_box_formula() {
    let inertia = box_body(12.0).local_inertia().unwrap();
    assert!(close(inertia.x, 52.0));
    assert!(close(inertia.y, 40.0));
    assert!(close(inertia.z, 20.0));
}

#[test]
fn static_inertia_is_zero_and_overflowing_dynamic_inertia_is_rejected() {
    let static_body = PhysicsBody::new(
        Collider::sphere(f64::MAX).unwrap(),
        0.0,
        0.0,
    ).unwrap();
    assert_eq!(static_body.local_inertia().unwrap(), Vec3::ZERO);
    assert!(PhysicsBody::new(
        Collider::sphere(f64::MAX).unwrap(),
        f64::MAX,
        0.0,
    ).is_err());
}

#[test]
fn inverse_inertia_rotates_local_axes_into_world_space() {
    let body = box_body(12.0);
    let orientation = Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap();
    let x_response = body.apply_inverse_inertia(orientation, Vec3::RIGHT).unwrap();
    let y_response = body.apply_inverse_inertia(orientation, Vec3::UP).unwrap();
    assert!(close(x_response.x, 1.0 / 20.0));
    assert!(close(x_response.y, 0.0));
    assert!(close(x_response.z, 0.0));
    assert!(close(y_response.x, 0.0));
    assert!(close(y_response.y, 1.0 / 40.0));
    assert!(close(y_response.z, 0.0));
}

#[test]
fn inverse_inertia_rejects_invalid_orientation_and_non_finite_torque() {
    let body = box_body(1.0);
    assert!(body.apply_inverse_inertia(Quat::new(0.0, 0.0, 0.0, 0.0), Vec3::UP).is_err());
    assert!(body.apply_inverse_inertia(
        Quat::IDENTITY,
        Vec3::new(f64::NAN, 0.0, 0.0),
    ).is_err());
}

#[test]
fn anisotropic_revolute_constraint_cancels_only_perpendicular_relative_spin() {
    let (mut world, a, b) = hinge_world();
    run(&mut world);
    let angular_a = world.get::<AngularVelocity>(a).unwrap().0;
    let angular_b = world.get::<AngularVelocity>(b).unwrap().0;
    let relative = angular_b - angular_a;
    assert!(close(relative.x, 0.0), "{relative:?}");
    assert!(close(relative.y, 2.0), "{relative:?}");
    assert!(close(relative.z, 0.0), "{relative:?}");
    assert!(close(angular_a.y, 2.0));
    assert!(close(angular_b.y, 4.0));
    assert_eq!(world.resource::<PhysicsReport>().unwrap().joints, 1);
}

#[test]
fn anisotropic_hinge_solution_is_deterministic() {
    let (mut first, a1, b1) = hinge_world();
    let (mut second, a2, b2) = hinge_world();
    run(&mut first);
    run(&mut second);
    assert_eq!(first.get::<AngularVelocity>(a1), second.get::<AngularVelocity>(a2));
    assert_eq!(first.get::<AngularVelocity>(b1), second.get::<AngularVelocity>(b2));
    assert_eq!(first.get::<Position>(a1), second.get::<Position>(a2));
    assert_eq!(first.get::<Position>(b1), second.get::<Position>(b2));
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
}
