//! Contact-point normal impulse and angular response contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, Velocity, World};
use keystone::math3d::{Quat, Vec3};
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, Orientation, PhysicsBody, PhysicsReport, PhysicsSystem,
};

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::ZERO));
    world.insert_resource(SimulationStep(0.0));
    world.insert_resource(PhysicsReport::default());
    world
}

fn body(mass: f64) -> PhysicsBody {
    PhysicsBody::new(Collider::box_(Vec3::ONE).unwrap(), mass, 0.0).unwrap()
}

fn run(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    schedule.run(world);
}

fn pair(mass_a: f64, mass_b: f64, offset: Vec3) -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, body(mass_a));
    world.insert(a, Orientation(Quat::IDENTITY));
    world.insert(a, Velocity(Vec3::UP));
    let b = world.spawn_with(Position(offset));
    world.insert(b, body(mass_b));
    world.insert(b, Orientation(Quat::IDENTITY));
    world.insert(b, Velocity(Vec3::UP * -1.0));
    (world, a, b)
}

fn angular_energy(world: &World, entity: keystone::ecs::Entity) -> f64 {
    let Some(angular) = world.get::<AngularVelocity>(entity) else { return 0.0; };
    let body = world.get::<PhysicsBody>(entity).unwrap();
    let inertia = body.local_inertia().unwrap();
    0.5 * (angular.0.x * angular.0.x * inertia.x
        + angular.0.y * angular.0.y * inertia.y
        + angular.0.z * angular.0.z * inertia.z)
}

fn total_energy(world: &World, entities: &[keystone::ecs::Entity]) -> f64 {
    entities.iter().map(|&entity| {
        let linear = world.get::<Velocity>(entity).map(|velocity| velocity.0.length_squared()).unwrap_or(0.0);
        let mass = world.get::<PhysicsBody>(entity).unwrap().mass;
        0.5 * mass * linear + angular_energy(world, entity)
    }).sum()
}

#[test]
fn off_center_normal_impulse_spins_bodies_and_cancels_contact_normal_speed() {
    let (mut world, a, b) = pair(1.0, 1.0, Vec3::new(0.8, 1.5, 0.0));
    run(&mut world);
    let angular_a = world.get::<AngularVelocity>(a).unwrap().0;
    let angular_b = world.get::<AngularVelocity>(b).unwrap().0;
    assert!(angular_a.z < -1e-6, "{angular_a:?}");
    assert!(angular_b.z < -1e-6, "{angular_b:?}");

    let r_a = Vec3::new(0.4, 0.75, 0.0);
    let r_b = Vec3::new(-0.4, -0.75, 0.0);
    let velocity_a = world.get::<Velocity>(a).unwrap().0;
    let velocity_b = world.get::<Velocity>(b).unwrap().0;
    let contact_a = velocity_a + angular_a.cross(r_a);
    let contact_b = velocity_b + angular_b.cross(r_b);
    assert!((contact_b - contact_a).dot(Vec3::UP).abs() < 1e-9);
}

#[test]
fn static_body_does_not_spin_while_dynamic_off_center_body_does() {
    let (mut world, a, b) = pair(0.0, 1.0, Vec3::new(0.8, 1.5, 0.0));
    run(&mut world);
    assert!(world.get::<AngularVelocity>(a).is_none());
    assert!(world.get::<AngularVelocity>(b).unwrap().0.z < -1e-6);
    assert_eq!(world.get::<Position>(a).unwrap().0, Vec3::ZERO);
}

#[test]
fn centered_normal_contact_does_not_create_spin() {
    let (mut world, a, b) = pair(1.0, 1.0, Vec3::new(0.0, 1.5, 0.0));
    run(&mut world);
    assert!(world.get::<AngularVelocity>(a).is_none());
    assert!(world.get::<AngularVelocity>(b).is_none());
    assert_eq!(world.get::<Velocity>(a).unwrap().0, Vec3::ZERO);
    assert_eq!(world.get::<Velocity>(b).unwrap().0, Vec3::ZERO);
}

#[test]
fn angular_normal_response_does_not_inject_kinetic_energy() {
    let (mut world, a, b) = pair(1.0, 1.0, Vec3::new(0.8, 1.5, 0.0));
    let before = total_energy(&world, &[a, b]);
    run(&mut world);
    let after = total_energy(&world, &[a, b]);
    assert!(after <= before + 1e-9, "before={before} after={after}");
}

#[test]
fn angular_contact_response_is_deterministic() {
    let (mut first, a1, b1) = pair(1.0, 1.0, Vec3::new(0.8, 1.5, 0.0));
    let (mut second, a2, b2) = pair(1.0, 1.0, Vec3::new(0.8, 1.5, 0.0));
    run(&mut first);
    run(&mut second);
    assert_eq!(first.get::<AngularVelocity>(a1), second.get::<AngularVelocity>(a2));
    assert_eq!(first.get::<AngularVelocity>(b1), second.get::<AngularVelocity>(b2));
    assert_eq!(first.get::<Velocity>(a1), second.get::<Velocity>(a2));
    assert_eq!(first.get::<Velocity>(b1), second.get::<Velocity>(b2));
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
}
