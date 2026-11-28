//! Symmetric clipped contact manifold contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, Velocity, World};
use keystone::math3d::Vec3;
use keystone::physics_world::{
    Collider, ContactCache, Gravity, PhysicsBody, PhysicsReport, PhysicsSystem,
};

fn face_world() -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::ZERO));
    world.insert_resource(SimulationStep(0.0));
    world.insert_resource(PhysicsReport::default());
    world.insert_resource(ContactCache::default());
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, Velocity(Vec3::UP));
    world.insert(a, PhysicsBody::new(Collider::box_(Vec3::ONE).unwrap(), 1.0, 0.0).unwrap());
    let b = world.spawn_with(Position(Vec3::new(0.0, 1.5, 0.0)));
    world.insert(b, Velocity(Vec3::UP * -1.0));
    world.insert(b, PhysicsBody::new(Collider::box_(Vec3::ONE).unwrap(), 1.0, 0.0).unwrap());
    (world, a, b)
}

fn run(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    schedule.run(world);
}

#[test]
fn face_contact_uses_four_symmetric_points() {
    let (mut world, _, _) = face_world();
    run(&mut world);
    assert_eq!(world.resource::<PhysicsReport>().unwrap().manifold_points, 4);
}

#[test]
fn symmetric_manifold_does_not_create_spin() {
    let (mut world, a, b) = face_world();
    run(&mut world);
    assert!(world.get::<keystone::physics_world::AngularVelocity>(a).is_none());
    assert!(world.get::<keystone::physics_world::AngularVelocity>(b).is_none());
}

#[test]
fn manifold_warm_start_is_aggregated_per_pair() {
    let (mut world, a, b) = face_world();
    run(&mut world);
    let cache = world.resource::<ContactCache>().unwrap();
    assert_eq!(cache.len(), 1);
    assert!(cache.impulse(a, b) > 0.0);
}

#[test]
fn manifold_solution_is_deterministic() {
    let (mut first, _, _) = face_world();
    let (mut second, _, _) = face_world();
    run(&mut first);
    run(&mut second);
    assert_eq!(first.resource::<PhysicsReport>(), second.resource::<PhysicsReport>());
    assert_eq!(first.resource::<ContactCache>(), second.resource::<ContactCache>());
}
