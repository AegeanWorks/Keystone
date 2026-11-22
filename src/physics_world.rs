//! Deterministic rigid-body physics integrated with the ECS world.
//!
//! A fixed-step semi-implicit integrator with sphere/sphere and sphere/AABB
//! contacts and a sequential-impulse resolver. All iteration is in stable
//! entity order, so replay hashes stay identical across processes.

use crate::ecs::{CommandBuffer, Entity, Position, System, Velocity, World};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Collision shape attached to a body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Collider {
    Sphere { radius: f64 },
    Box { half: Vec3 },
}

impl Collider {
    pub fn sphere(radius: f64) -> crate::error::Result<Self> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(crate::error::KeystoneError::invalid("sphere radius must be finite and positive"));
        }
        Ok(Self::Sphere { radius })
    }

    pub fn box_(half: Vec3) -> crate::error::Result<Self> {
        half.require_finite("box half extents")?;
        if half.x <= 0.0 || half.y <= 0.0 || half.z <= 0.0 {
            return Err(crate::error::KeystoneError::invalid("box half extents must be positive"));
        }
        Ok(Self::Box { half })
    }

    fn bounding_radius(&self) -> f64 {
        match self {
            Self::Sphere { radius } => *radius,
            Self::Box { half } => half.length(),
        }
    }
}

/// Mass and restitution of a simulated body. Mass 0 means static.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsBody {
    pub collider: Collider,
    pub mass: f64,
    pub restitution: f64,
}

impl PhysicsBody {
    pub fn new(collider: Collider, mass: f64, restitution: f64) -> crate::error::Result<Self> {
        if !mass.is_finite() || mass < 0.0 {
            return Err(crate::error::KeystoneError::invalid("mass must be finite and non-negative"));
        }
        if !restitution.is_finite() || !(0.0..=1.0).contains(&restitution) {
            return Err(crate::error::KeystoneError::invalid("restitution must be in [0, 1]"));
        }
        Ok(Self { collider, mass, restitution })
    }

    fn inverse_mass(&self) -> f64 { if self.mass == 0.0 { 0.0 } else { 1.0 / self.mass } }
}

/// Global gravity resource (default: Earth-like downward).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gravity(pub Vec3);

impl Default for Gravity {
    fn default() -> Self { Self(Vec3::new(0.0, -9.81, 0.0)) }
}

/// Per-frame physics counters, useful for replay proofs and HUDs.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PhysicsReport {
    pub steps: u64,
    pub contacts: u64,
    pub resolved: u64,
}

impl PhysicsReport {
    pub fn to_json(&self) -> Value {
        json!({"steps": self.steps, "contacts": self.contacts, "resolved": self.resolved})
    }
}

/// Broadphase pair: two entities whose bounding spheres overlap.
fn overlapping_pairs(world: &World) -> Vec<(Entity, Entity)> {
    let bodies = world.query::<PhysicsBody>();
    let positions = world.query::<Position>();
    let mut pairs = Vec::new();
    for index in 0..bodies.len() {
        let (a, body_a) = bodies[index];
        let Some(pos_a) = positions.iter().find(|(entity, _)| *entity == a).map(|(_, p)| p.0) else { continue; };
        for (b, body_b) in bodies.iter().skip(index + 1) {
            let Some(pos_b) = positions.iter().find(|(entity, _)| *entity == *b).map(|(_, p)| p.0) else { continue; };
            let reach = body_a.collider.bounding_radius() + body_b.collider.bounding_radius();
            if (pos_b - pos_a).length_squared() <= reach * reach {
                pairs.push((a, *b));
            }
        }
    }
    pairs
}

/// Narrowphase contact for two sphere bodies, or a sphere against a box.
fn contact(world: &World, a: Entity, b: Entity) -> Option<(Vec3, f64)> {
    let (body_a, body_b) = (world.get::<PhysicsBody>(a)?, world.get::<PhysicsBody>(b)?);
    let pos_a = world.get::<Position>(a)?.0;
    let pos_b = world.get::<Position>(b)?.0;
    match (body_a.collider, body_b.collider) {
        (Collider::Sphere { radius: ra }, Collider::Sphere { radius: rb }) => {
            let delta = pos_b - pos_a;
            let distance = delta.length();
            let penetration = ra + rb - distance;
            if penetration <= 0.0 { return None; }
            let normal = if distance > 1e-9 { delta / distance } else { Vec3::RIGHT };
            Some((normal, penetration))
        }
        (Collider::Sphere { radius }, Collider::Box { half }) => {
            let local = pos_a - pos_b;
            let clamped = Vec3::new(
                local.x.clamp(-half.x, half.x),
                local.y.clamp(-half.y, half.y),
                local.z.clamp(-half.z, half.z),
            );
            let delta = local - clamped;
            let distance = delta.length();
            if distance >= radius { return None; }
            let normal = if distance > 1e-9 { delta / distance } else { Vec3::UP };
            Some((normal, radius - distance))
        }
        (Collider::Box { half: _ }, Collider::Sphere { radius: _ }) => {
            contact(world, b, a).map(|(normal, depth)| (normal * -1.0, depth))
        }
        (Collider::Box { .. }, Collider::Box { .. }) => None, // box/box deferred
    }
}

/// ECS system integrating rigid bodies and resolving contacts.
pub struct PhysicsSystem;

impl System for PhysicsSystem {
    fn name(&self) -> &'static str { "physics" }

    fn run(&mut self, world: &mut World, _commands: &mut CommandBuffer) {
        let gravity = world.resource::<Gravity>().map(|g| g.0).unwrap_or_else(|| Gravity::default().0);
        let dt = world.resource::<crate::ecs::SimulationStep>()
            .map(|step| step.0).unwrap_or(crate::replay::FIXED_STEP);

        // 1. Integrate forces.
        let velocities: Vec<(Entity, Vec3)> = world.query::<Velocity>()
            .into_iter().map(|(entity, _)| (entity, gravity * dt)).collect();
        for (entity, delta) in velocities {
            if let Some(velocity) = world.get_mut::<Velocity>(entity) { velocity.0 = velocity.0 + delta; }
        }

        // 2. Integrate positions.
        let movers: Vec<(Entity, Vec3)> = world.query2::<Velocity, PhysicsBody>()
            .into_iter().map(|(entity, velocity, _)| (entity, velocity.0 * dt)).collect();
        for (entity, delta) in movers {
            if let Some(position) = world.get_mut::<Position>(entity) { position.0 = position.0 + delta; }
        }

        // 3. Detect and resolve contacts in stable order.
        let pairs = overlapping_pairs(world);
        let mut report = world.resource::<PhysicsReport>().copied().unwrap_or_default();
        report.steps += 1;
        report.contacts += pairs.len() as u64;
        for (a, b) in pairs {
            let Some((normal, penetration)) = contact(world, a, b) else { continue; };
            let (body_a, body_b) = match (world.get::<PhysicsBody>(a), world.get::<PhysicsBody>(b)) {
                (Some(x), Some(y)) => (*x, *y),
                _ => continue,
            };
            let inv_a = body_a.inverse_mass();
            let inv_b = body_b.inverse_mass();
            let inv_sum = inv_a + inv_b;
            if inv_sum == 0.0 { continue; }

            // Positional correction prevents sinking.
            let correction = normal * (penetration / inv_sum * 0.8);
            if let Some(p) = world.get_mut::<Position>(a) { p.0 = p.0 - correction * inv_a; }
            if let Some(p) = world.get_mut::<Position>(b) { p.0 = p.0 + correction * inv_b; }

            // Sequential impulse along the contact normal.
            let va = world.get::<Velocity>(a).map(|v| v.0).unwrap_or(Vec3::ZERO);
            let vb = world.get::<Velocity>(b).map(|v| v.0).unwrap_or(Vec3::ZERO);
            let closing = (vb - va).dot(normal);
            if closing >= 0.0 { continue; }
            let impulse = -(1.0 + body_a.restitution.min(body_b.restitution)) * closing / inv_sum;
            let delta_v = normal * impulse;
            if let Some(v) = world.get_mut::<Velocity>(a) { v.0 = v.0 - delta_v * inv_a; }
            if let Some(v) = world.get_mut::<Velocity>(b) { v.0 = v.0 + delta_v * inv_b; }
            report.resolved += 1;
        }
        world.insert_resource(report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::Schedule;

    fn world_with_bodies() -> World {
        let mut world = World::new();
        world.insert_resource(Gravity(Vec3::ZERO));
        world.insert_resource(PhysicsReport::default());
        world
    }

    #[test]
    fn gravity_accelerates_dynamic_bodies() {
        let mut world = world_with_bodies();
        world.insert_resource(Gravity(Vec3::new(0.0, -10.0, 0.0)));
        let entity = world.spawn_with(Position(Vec3::ZERO));
        world.insert(entity, Velocity(Vec3::ZERO));
        world.insert(entity, PhysicsBody::new(Collider::sphere(0.5).unwrap(), 1.0, 0.0).unwrap());
        let mut schedule = Schedule::new();
        schedule.add(PhysicsSystem);
        schedule.run(&mut world);
        assert!((world.get::<Velocity>(entity).unwrap().0.y + 10.0 / 60.0).abs() < 1e-9);
        assert!(world.get::<Position>(entity).unwrap().0.y < 0.0);
        assert_eq!(world.resource::<PhysicsReport>().unwrap().steps, 1);
    }

    #[test]
    fn spheres_collide_and_separate() {
        let mut world = world_with_bodies();
        let a = world.spawn_with(Position(Vec3::ZERO));
        world.insert(a, Velocity(Vec3::new(1.0, 0.0, 0.0)));
        world.insert(a, PhysicsBody::new(Collider::sphere(0.5).unwrap(), 1.0, 1.0).unwrap());
        let b = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
        world.insert(b, Velocity(Vec3::new(-1.0, 0.0, 0.0)));
        world.insert(b, PhysicsBody::new(Collider::sphere(0.5).unwrap(), 1.0, 1.0).unwrap());
        let mut schedule = Schedule::new();
        schedule.add(PhysicsSystem);
        schedule.run(&mut world);
        let report = world.resource::<PhysicsReport>().unwrap();
        assert_eq!(report.contacts, 1);
        assert_eq!(report.resolved, 1);
        assert!(world.get::<Velocity>(a).unwrap().0.x < 0.0, "first body must reverse");
        assert!(world.get::<Velocity>(b).unwrap().0.x > 0.0, "second body must reverse");
    }

    #[test]
    fn static_bodies_do_not_move() {
        let mut world = world_with_bodies();
        world.insert_resource(Gravity(Vec3::new(0.0, -10.0, 0.0)));
        let ground = world.spawn_with(Position(Vec3::ZERO));
        world.insert(ground, PhysicsBody::new(Collider::box_(Vec3::new(2.0, 0.1, 2.0)).unwrap(), 0.0, 0.5).unwrap());
        let mut schedule = Schedule::new();
        schedule.add(PhysicsSystem);
        schedule.run(&mut world);
        assert_eq!(world.get::<Position>(ground).unwrap().0, Vec3::ZERO);
    }

    #[test]
    fn validation_rejects_bad_shapes() {
        assert!(Collider::sphere(0.0).is_err());
        assert!(Collider::box_(Vec3::new(1.0, 0.0, 1.0)).is_err());
        assert!(PhysicsBody::new(Collider::sphere(1.0).unwrap(), -1.0, 0.0).is_err());
        assert!(PhysicsBody::new(Collider::sphere(1.0).unwrap(), 1.0, 2.0).is_err());
    }
}
