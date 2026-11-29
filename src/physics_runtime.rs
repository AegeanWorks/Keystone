//! Broadphase verification and benchmark for the fixed-step physics runtime.

use crate::ecs::{Entity, Position, Velocity, World};
use crate::math3d::Vec3;
use crate::physics_world::{broadphase_pairs, Collider, PhysicsBody};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

/// Reference brute-force pair scan with the same reach test as the solver.
pub fn brute_force_pairs(world: &World) -> Vec<(Entity, Entity)> {
    let bodies = world.query::<PhysicsBody>();
    let positions: BTreeMap<Entity, Vec3> = world.query::<Position>()
        .into_iter().map(|(entity, position)| (entity, position.0)).collect();
    let mut pairs = Vec::new();
    for index in 0..bodies.len() {
        let (entity_a, body_a) = bodies[index];
        let Some(position_a) = positions.get(&entity_a) else { continue; };
        for (entity_b, body_b) in bodies.iter().skip(index + 1) {
            let Some(position_b) = positions.get(entity_b) else { continue; };
            let reach = body_a.collider.bounding_radius() + body_b.collider.bounding_radius();
            if (*position_b - *position_a).length_squared() <= reach * reach {
                pairs.push((entity_a, *entity_b));
            }
        }
    }
    pairs.sort_by_key(|(a, b)| (a.0, b.0));
    pairs
}

fn benchmark_world(count: usize) -> World {
    let mut world = World::new();
    for index in 0..count {
        let entity = world.spawn();
        let x = (index % 8) as f64 * 0.5;
        let y = (index / 8) as f64 * 0.5;
        world.insert(entity, Position(Vec3::new(x, y, 0.0)));
        world.insert(entity, Velocity(Vec3::ZERO));
        world.insert(entity, PhysicsBody::new(Collider::sphere(0.6).unwrap(), 1.0, 0.5)
            .expect("benchmark body is valid"));
    }
    world
}

/// Measured broadphase correctness and throughput.
#[derive(Debug, Clone, PartialEq)]
pub struct BroadphaseBenchmark {
    pub label: String,
    pub bodies: usize,
    pub pairs: usize,
    pub equivalent: bool,
    pub median_ns: u128,
}

impl BroadphaseBenchmark {
    pub fn report(&self) -> Value {
        json!({
            "label": self.label, "bodies": self.bodies, "pairs": self.pairs,
            "equivalent": self.equivalent, "median_ns": self.median_ns,
        })
    }
}

pub fn benchmark_broadphase(bodies: usize, repeats: usize) -> BroadphaseBenchmark {
    let bodies = bodies.max(1);
    let world = benchmark_world(bodies);
    let expected = brute_force_pairs(&world);
    let mut samples = Vec::with_capacity(repeats.max(1));
    let mut equivalent = true;
    for _ in 0..repeats.max(1) {
        let start = Instant::now();
        let actual = broadphase_pairs(&world);
        samples.push(start.elapsed().as_nanos());
        if actual != expected { equivalent = false; }
    }
    samples.sort_unstable();
    BroadphaseBenchmark {
        label: "physics-broadphase".to_string(), bodies, pairs: expected.len(),
        equivalent, median_ns: samples[samples.len() / 2],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_world_has_no_pairs() {
        assert!(brute_force_pairs(&World::new()).is_empty());
        assert!(broadphase_pairs(&World::new()).is_empty());
    }
}
