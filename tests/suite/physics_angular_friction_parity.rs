//! Opt-in angular contact friction contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, Velocity, World};
use keystone::math3d::Vec3;
use keystone::physics_world::{
    AngularVelocity, Collider, Gravity, PhysicsBody, PhysicsReport, PhysicsSystem,
};

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::ZERO));
    world.insert_resource(SimulationStep(0.0));
    world.insert_resource(PhysicsReport::default());
    world
}

fn body(mass: f64, angular_friction: f64) -> PhysicsBody {
    PhysicsBody::new(Collider::sphere(0.5).unwrap(), mass, 0.0)
        .unwrap()
        .with_angular_friction(angular_friction)
        .unwrap()
}

fn pair(
    mass_a: f64,
    mass_b: f64,
    friction_a: f64,
    friction_b: f64,
) -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, Velocity(Vec3::new(1.0, 2.0, 0.0)));
    world.insert(a, body(mass_a, friction_a));
    let b = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
    world.insert(b, Velocity(Vec3::new(-1.0, 0.0, 0.0)));
    world.insert(b, body(mass_b, friction_b));
    (world, a, b)
}

fn run(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    schedule.run(world);
}

fn energy(world: &World, entity: keystone::ecs::Entity) -> f64 {
    let mass = world.get::<PhysicsBody>(entity).unwrap().mass;
    let linear = world.get::<Velocity>(entity).map(|v| v.0.length_squared()).unwrap_or(0.0);
    let angular = world.get::<AngularVelocity>(entity).map(|v| v.0.length_squared()).unwrap_or(0.0);
    let body = world.get::<PhysicsBody>(entity).unwrap();
    let inertia = body.local_inertia().unwrap();
    0.5 * mass * linear + 0.5 * (angular * inertia.x)
}

#[test]
fn angular_friction_configuration_is_validated() {
    for invalid in [-0.01, 1.01, f64::NAN, f64::INFINITY] {
        assert!(body(1.0, 0.0).with_angular_friction(invalid).is_err());
    }
    assert_eq!(body(1.0, 0.0).angular_friction, 0.0);
    assert_eq!(body(1.0, 0.5).angular_friction, 0.5);
}

#[test]
fn angular_friction_spins_bodies_and_reduces_contact_slip() {
    let (mut world, a, b) = pair(1.0, 1.0, 1.0, 1.0);
    run(&mut world);
    let angular_a = world.get::<AngularVelocity>(a).unwrap().0;
    let angular_b = world.get::<AngularVelocity>(b).unwrap().0;
    assert!(angular_a.z.abs() > 1e-6, "{angular_a:?}");
    assert!(angular_b.z.abs() > 1e-6, "{angular_b:?}");

    let r_a = Vec3::new(0.5, 0.0, 0.0);
    let r_b = Vec3::new(-0.3, 0.0, 0.0);
    let va = world.get::<Velocity>(a).unwrap().0 + angular_a.cross(r_a);
    let vb = world.get::<Velocity>(b).unwrap().0 + angular_b.cross(r_b);
    assert!((vb - va).y.abs() < 1e-9, "contact tangential slip must vanish: {va:?} {vb:?}");
}

#[test]
fn default_bodies_do_not_acquire_spin() {
    let (mut world, a, b) = pair(1.0, 1.0, 0.0, 0.0);
    run(&mut world);
    assert!(world.get::<AngularVelocity>(a).is_none());
    assert!(world.get::<AngularVelocity>(b).is_none());
}

#[test]
fn static_body_receives_no_torque_while_dynamic_body_spins() {
    let (mut world, a, b) = pair(0.0, 1.0, 1.0, 1.0);
    run(&mut world);
    assert!(world.get::<AngularVelocity>(a).is_none());
    assert!(world.get::<AngularVelocity>(b).unwrap().0.z.abs() > 1e-6);
}

#[test]
fn angular_friction_does_not_inject_energy_and_is_deterministic() {
    let (mut first, a1, b1) = pair(1.0, 1.0, 1.0, 1.0);
    let before = energy(&first, a1) + energy(&first, b1);
    run(&mut first);
    let after = energy(&first, a1) + energy(&first, b1);
    assert!(after <= before + 1e-9, "before={before} after={after}");

    let (mut second, a2, b2) = pair(1.0, 1.0, 1.0, 1.0);
    run(&mut second);
    assert_eq!(first.get::<Velocity>(a1), second.get::<Velocity>(a2));
    assert_eq!(first.get::<Velocity>(b1), second.get::<Velocity>(b2));
    assert_eq!(first.get::<AngularVelocity>(a1), second.get::<AngularVelocity>(a2));
    assert_eq!(first.get::<AngularVelocity>(b1), second.get::<AngularVelocity>(b2));
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
}
