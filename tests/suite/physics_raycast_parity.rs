//! Deterministic rigid-body raycast contracts.

use keystone as k;
use k::ecs::{Entity, Position, World};
use k::math3d::{Quat, Vec3};
use k::physics_world::{
    raycast, raycast_all, Collider, Orientation, PhysicsBody, PhysicsRay, PhysicsRayHit,
};
use std::collections::BTreeSet;
use std::f64::consts::FRAC_PI_2;

fn sphere(world: &mut World, center: Vec3, radius: f64) -> Entity {
    let entity = world.spawn();
    world.insert(entity, Position(center));
    world.insert(entity, PhysicsBody::new(Collider::sphere(radius).unwrap(), 0.0, 0.0).unwrap());
    entity
}

fn box_body(world: &mut World, center: Vec3, half: Vec3, rotation: Option<Quat>) -> Entity {
    let entity = world.spawn();
    world.insert(entity, Position(center));
    world.insert(entity, PhysicsBody::new(Collider::box_(half).unwrap(), 0.0, 0.0).unwrap());
    if let Some(rotation) = rotation {
        world.insert(entity, Orientation(rotation));
    }
    entity
}

fn ray(origin: Vec3, direction: Vec3) -> PhysicsRay {
    PhysicsRay::new(origin, direction).unwrap()
}

#[test]
fn raycast_returns_nearest_sphere_hit_with_surface_normal() {
    let mut world = World::new();
    let first = sphere(&mut world, Vec3::ZERO, 1.0);
    let _second = sphere(&mut world, Vec3::new(5.0, 0.0, 0.0), 1.0);
    let hit = raycast(&world, ray(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)), 20.0, None).unwrap().unwrap();
    assert_eq!(hit.entity, first);
    assert!((hit.distance - 9.0).abs() < 1e-9);
    assert!((hit.point - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-9);
    assert!((hit.normal - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-9);
    assert!(raycast(&world, ray(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)), 5.0, None).unwrap().is_none());
}

#[test]
fn raycast_hits_oriented_boxes_in_local_space() {
    let mut world = World::new();
    box_body(&mut world, Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), None);
    let straight = raycast(&world, ray(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)), 20.0, None).unwrap().unwrap();
    assert!((straight.distance - 9.0).abs() < 1e-9);
    let rotation = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), FRAC_PI_2).unwrap();
    box_body(&mut world, Vec3::new(20.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 3.0), Some(rotation));
    let turned = raycast(&world, ray(Vec3::new(10.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)), 20.0, None).unwrap().unwrap();
    assert!((turned.distance - 7.0).abs() < 1e-9, "rotated box exposes its local Z extent");
    assert!(turned.normal.x < -0.99);
}

#[test]
fn raycast_respects_ignore_set_and_is_deterministic() {
    let mut world = World::new();
    let near = sphere(&mut world, Vec3::ZERO, 1.0);
    let far = sphere(&mut world, Vec3::new(5.0, 0.0, 0.0), 1.0);
    let query = ray(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
    let ignored = BTreeSet::from([near]);
    let hit = raycast(&world, query, 20.0, Some(&ignored)).unwrap().unwrap();
    assert_eq!(hit.entity, far);
    assert_eq!(raycast(&world, query, 20.0, None).unwrap(), raycast(&world, query, 20.0, None).unwrap());
}

#[test]
fn raycast_all_returns_sorted_hits() {
    let mut world = World::new();
    let near = sphere(&mut world, Vec3::ZERO, 1.0);
    let far = sphere(&mut world, Vec3::new(5.0, 0.0, 0.0), 1.0);
    let hits = raycast_all(&world, ray(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)), 20.0, None).unwrap();
    assert_eq!(hits.iter().map(|hit: &PhysicsRayHit| hit.entity).collect::<Vec<_>>(), vec![near, far]);
    assert!(hits[0].distance < hits[1].distance);
}

#[test]
fn invalid_rays_are_rejected() {
    assert!(PhysicsRay::new(Vec3::ZERO, Vec3::ZERO).is_err());
    assert!(PhysicsRay::new(Vec3::ZERO, Vec3::new(f64::NAN, 0.0, 0.0)).is_err());
    let world = World::new();
    assert!(raycast(&world, ray(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)), -1.0, None).is_err());
    assert!(raycast(&world, ray(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)), f64::NAN, None).is_err());
}
