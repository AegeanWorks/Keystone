//! Deterministic rigid-body overlap query contracts.

use keystone as k;
use k::ecs::{Entity, Position, World};
use k::math3d::{Quat, Vec3};
use k::physics_world::{
    overlap_point, overlap_sphere, Collider, Orientation, PhysicsBody,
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

#[test]
fn point_overlap_finds_spheres_and_boxes() {
    let mut world = World::new();
    let inside_sphere = sphere(&mut world, Vec3::ZERO, 2.0);
    let inside_box = box_body(&mut world, Vec3::new(10.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 3.0), None);
    sphere(&mut world, Vec3::new(30.0, 0.0, 0.0), 1.0);
    let hits = overlap_point(&world, Vec3::new(1.0, 0.0, 0.0), None).unwrap();
    assert_eq!(hits, vec![inside_sphere]);
    let hits = overlap_point(&world, Vec3::new(10.0, 2.0, 3.0), None).unwrap();
    assert_eq!(hits, vec![inside_box]);
    assert!(overlap_point(&world, Vec3::new(30.0, 0.0, 0.0), None).unwrap().len() == 1);
}

#[test]
fn sphere_overlap_uses_touching_boundary_and_sorted_ids() {
    let mut world = World::new();
    let first = sphere(&mut world, Vec3::ZERO, 1.0);
    let second = sphere(&mut world, Vec3::new(3.0, 0.0, 0.0), 1.0);
    sphere(&mut world, Vec3::new(20.0, 0.0, 0.0), 1.0);
    assert_eq!(overlap_sphere(&world, Vec3::new(1.5, 0.0, 0.0), 0.5, None).unwrap(), vec![first, second]);
    assert!(overlap_sphere(&world, Vec3::new(1.5, 0.0, 0.0), 0.49, None).unwrap().is_empty());
}

#[test]
fn sphere_overlap_respects_box_rotation_and_ignore_set() {
    let mut world = World::new();
    let near = sphere(&mut world, Vec3::ZERO, 1.0);
    let boxed = box_body(&mut world, Vec3::new(10.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 3.0), None);
    assert_eq!(overlap_sphere(&world, Vec3::new(8.5, 0.0, 0.0), 0.6, None).unwrap(), vec![boxed]);
    let rotation = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), FRAC_PI_2).unwrap();
    box_body(&mut world, Vec3::new(20.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 3.0), Some(rotation));
    assert_eq!(overlap_sphere(&world, Vec3::new(22.5, 0.0, 0.0), 0.6, None).unwrap().len(), 1);
    let ignored = BTreeSet::from([near, boxed]);
    assert!(overlap_sphere(&world, Vec3::new(8.5, 0.0, 0.0), 0.6, Some(&ignored)).unwrap().is_empty());
}

#[test]
fn overlap_queries_validate_inputs() {
    let world = World::new();
    assert!(overlap_point(&world, Vec3::new(f64::NAN, 0.0, 0.0), None).is_err());
    assert!(overlap_sphere(&world, Vec3::ZERO, 0.0, None).is_err());
    assert!(overlap_sphere(&world, Vec3::ZERO, f64::NAN, None).is_err());
    assert!(overlap_sphere(&world, Vec3::ZERO, 1.0, None).unwrap().is_empty());
}
