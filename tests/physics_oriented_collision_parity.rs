//! Orientation-aware sphere/box and box/box narrowphase contracts.

use keystone::ecs::{Position, Schedule, SimulationStep, World};
use keystone::math3d::{Quat, Vec3};
use keystone::physics_world::{
    Collider, Gravity, Orientation, PhysicsBody, PhysicsReport, PhysicsSystem,
};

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

fn close(left: Vec3, right: Vec3) -> bool {
    (left - right).length() < 1e-9
}

fn box_body(mass: f64, half: Vec3) -> PhysicsBody {
    PhysicsBody::new(Collider::box_(half).unwrap(), mass, 0.0).unwrap()
}

fn sphere(mass: f64, radius: f64) -> PhysicsBody {
    PhysicsBody::new(Collider::sphere(radius).unwrap(), mass, 0.0).unwrap()
}

#[test]
fn rotated_sphere_box_uses_the_thin_local_face_normal() {
    let mut world = world();
    let ball = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
    world.insert(ball, sphere(1.0, 0.5));
    let wall = world.spawn_with(Position(Vec3::ZERO));
    world.insert(wall, box_body(0.0, Vec3::new(2.0, 0.5, 0.5)));
    world.insert(wall, Orientation(Quat::from_axis_angle(
        Vec3::UP,
        std::f64::consts::FRAC_PI_2,
    ).unwrap()));
    run(&mut world);
    assert!(close(world.get::<Position>(ball).unwrap().0, Vec3::new(0.96, 0.0, 0.0)));
    assert_eq!(world.get::<Position>(wall).unwrap().0, Vec3::ZERO);
}

#[test]
fn reversed_sphere_box_order_pushes_the_sphere_away_from_the_rotated_face() {
    let mut world = world();
    let orientation = Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_2).unwrap();
    let wall = world.spawn_with(Position(Vec3::ZERO));
    world.insert(wall, box_body(0.0, Vec3::new(2.0, 0.5, 0.5)));
    world.insert(wall, Orientation(orientation));
    let ball = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
    world.insert(ball, sphere(1.0, 0.5));
    run(&mut world);
    assert!(close(world.get::<Position>(ball).unwrap().0, Vec3::new(0.96, 0.0, 0.0)));
}

#[test]
fn rotated_boxes_do_not_collide_when_only_their_world_aabbs_overlap() {
    let mut world = world();
    let orientation = Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_4).unwrap();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, box_body(1.0, Vec3::new(2.0, 0.25, 0.25)));
    world.insert(a, Orientation(orientation));
    let b = world.spawn_with(Position(Vec3::new(0.0, 0.0, 1.0)));
    world.insert(b, box_body(1.0, Vec3::new(2.0, 0.25, 0.25)));
    world.insert(b, Orientation(orientation));
    run(&mut world);
    assert_eq!(world.get::<Position>(a).unwrap().0, Vec3::ZERO);
    assert_eq!(world.get::<Position>(b).unwrap().0, Vec3::new(0.0, 0.0, 1.0));
}

#[test]
fn overlapping_rotated_boxes_separate_along_the_minimum_sat_axis() {
    let mut world = world();
    let orientation = Quat::from_axis_angle(Vec3::UP, std::f64::consts::FRAC_PI_4).unwrap();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, box_body(1.0, Vec3::new(2.0, 0.25, 0.25)));
    world.insert(a, Orientation(orientation));
    let b = world.spawn_with(Position(Vec3::new(0.0, 0.0, 0.2)));
    world.insert(b, box_body(1.0, Vec3::new(2.0, 0.25, 0.25)));
    world.insert(b, Orientation(orientation));
    run(&mut world);
    let movement = world.get::<Position>(b).unwrap().0 - Vec3::new(0.0, 0.0, 0.2);
    let expected = orientation.rotate(Vec3::new(0.0, 0.0, 1.0)).unwrap();
    assert!(close(movement.normalized(), expected), "{movement:?} expected {expected:?}");
    assert!(movement.dot(expected) > 0.0);
}

#[test]
fn identity_boxes_keep_the_existing_positive_axis_tie_break() {
    let mut world = world();
    let a = world.spawn_with(Position(Vec3::ZERO));
    world.insert(a, box_body(1.0, Vec3::ONE));
    let b = world.spawn_with(Position(Vec3::new(1.5, 1.5, 0.0)));
    world.insert(b, box_body(1.0, Vec3::ONE));
    run(&mut world);
    let a = world.get::<Position>(a).unwrap().0;
    let b = world.get::<Position>(b).unwrap().0;
    assert!(a.x < 0.0 && b.x > 1.5);
    assert_eq!(a.y, 0.0);
    assert_eq!(b.y, 1.5);
}

#[test]
fn invalid_orientation_skips_oriented_narrowphase_without_moving_bodies() {
    let mut world = world();
    let ball = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
    world.insert(ball, sphere(1.0, 0.5));
    let wall = world.spawn_with(Position(Vec3::ZERO));
    world.insert(wall, box_body(0.0, Vec3::new(2.0, 0.5, 0.5)));
    world.insert(wall, Orientation(Quat::new(0.0, 0.0, 0.0, 0.0)));
    run(&mut world);
    assert_eq!(world.get::<Position>(ball).unwrap().0, Vec3::new(0.8, 0.0, 0.0));
    assert_eq!(world.get::<Position>(wall).unwrap().0, Vec3::ZERO);
}
