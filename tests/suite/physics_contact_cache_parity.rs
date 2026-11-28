//! Persistent contact cache and warm-start contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, Velocity, World};
use keystone::math3d::Vec3;
use keystone::physics_world::{
    Collider, ContactCache, Gravity, PhysicsBody, PhysicsReport, PhysicsSystem,
};

fn world() -> (World, keystone::ecs::Entity, keystone::ecs::Entity) {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::new(0.0, -10.0, 0.0)));
    world.insert_resource(SimulationStep(1.0 / 60.0));
    world.insert_resource(PhysicsReport::default());
    world.insert_resource(ContactCache::default());
    let ground = world.spawn_with(Position(Vec3::new(0.0, -1.0, 0.0)));
    world.insert(ground, PhysicsBody::new(
        Collider::box_(Vec3::new(5.0, 0.5, 5.0)).unwrap(),
        0.0,
        0.0,
    ).unwrap());
    let ball = world.spawn_with(Position(Vec3::ZERO));
    world.insert(ball, Velocity(Vec3::ZERO));
    world.insert(ball, PhysicsBody::new(Collider::sphere(0.5).unwrap(), 1.0, 0.0).unwrap());
    (world, ground, ball)
}

fn run(world: &mut World, steps: usize, clear_each_step: bool) {
    let mut schedule = Schedule::new();
    schedule.add(PhysicsSystem);
    for _ in 0..steps {
        if clear_each_step {
            world.insert_resource(ContactCache::default());
        }
        schedule.run(world);
    }
}

#[test]
fn resting_contact_accumulates_a_sorted_pair_impulse() {
    let (mut world, ground, ball) = world();
    run(&mut world, 10, false);
    let cache = world.resource::<ContactCache>().unwrap();
    assert!(cache.len() > 0);
    assert!(cache.impulse(ground, ball) > 0.0);
    assert_eq!(cache.impulse(ground, ball), cache.impulse(ball, ground));
}

#[test]
fn warm_start_reduces_resting_penetration() {
    let (mut cached, _, cached_ball) = world();
    run(&mut cached, 120, false);
    let (mut fresh, _, fresh_ball) = world();
    run(&mut fresh, 120, true);
    let cached_y = cached.get::<Position>(cached_ball).unwrap().0.y;
    let fresh_y = fresh.get::<Position>(fresh_ball).unwrap().0.y;
    assert!(cached_y > fresh_y, "cached={cached_y} fresh={fresh_y}");
}

#[test]
fn contact_cache_expires_when_the_pair_separates() {
    let (mut world, _, ball) = world();
    run(&mut world, 10, false);
    assert_eq!(world.resource::<ContactCache>().unwrap().len(), 1);
    world.get_mut::<Position>(ball).unwrap().0 = Vec3::new(0.0, 20.0, 0.0);
    world.get_mut::<Velocity>(ball).unwrap().0 = Vec3::ZERO;
    run(&mut world, 1, false);
    assert_eq!(world.resource::<ContactCache>().unwrap().len(), 0);
}

#[test]
fn simulation_works_without_a_preinserted_contact_cache() {
    let mut world = World::new();
    world.insert_resource(Gravity(Vec3::new(0.0, -10.0, 0.0)));
    world.insert_resource(SimulationStep(1.0 / 60.0));
    world.insert_resource(PhysicsReport::default());
    let ground = world.spawn_with(Position(Vec3::new(0.0, -1.0, 0.0)));
    world.insert(ground, PhysicsBody::new(
        Collider::box_(Vec3::new(5.0, 0.5, 5.0)).unwrap(), 0.0, 0.0,
    ).unwrap());
    let ball = world.spawn_with(Position(Vec3::ZERO));
    world.insert(ball, Velocity(Vec3::ZERO));
    world.insert(ball, PhysicsBody::new(Collider::sphere(0.5).unwrap(), 1.0, 0.0).unwrap());
    assert!(world.resource::<ContactCache>().is_none());
    run(&mut world, 10, false);
    assert!(world.resource::<ContactCache>().is_some());
}

#[test]
fn contact_cache_solution_is_deterministic() {
    let (mut first, _, first_ball) = world();
    let (mut second, _, second_ball) = world();
    run(&mut first, 60, false);
    run(&mut second, 60, false);
    assert_eq!(
        first.get::<Position>(first_ball),
        second.get::<Position>(second_ball)
    );
    assert_eq!(
        first.get::<Velocity>(first_ball),
        second.get::<Velocity>(second_ball)
    );
    assert_eq!(
        first.resource::<ContactCache>(),
        second.resource::<ContactCache>()
    );
}
