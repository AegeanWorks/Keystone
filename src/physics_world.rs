//! Deterministic rigid-body physics integrated with the ECS world.
//!
//! A fixed-step semi-implicit integrator with sphere/sphere, sphere/oriented-box
//! and oriented-box contacts plus a sequential-impulse resolver with angular
//! normal response at deterministic contact points. All iteration is in stable
//! entity order, so replay hashes stay identical across processes.

use crate::broadphase::SpatialGrid;
use crate::ecs::{CommandBuffer, Entity, Position, System, Velocity, World};
use crate::physics::AABB;
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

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

    pub fn bounding_radius(&self) -> f64 {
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
    pub friction: f64,
    pub angular_friction: f64,
}

impl PhysicsBody {
    pub fn new(collider: Collider, mass: f64, restitution: f64) -> crate::error::Result<Self> {
        if !mass.is_finite() || mass < 0.0 {
            return Err(crate::error::KeystoneError::invalid("mass must be finite and non-negative"));
        }
        if !restitution.is_finite() || !(0.0..=1.0).contains(&restitution) {
            return Err(crate::error::KeystoneError::invalid("restitution must be in [0, 1]"));
        }
        let body = Self { collider, mass, restitution, friction: 0.0, angular_friction: 0.0 };
        body.local_inertia()?;
        Ok(body)
    }

    pub fn with_friction(mut self, friction: f64) -> crate::error::Result<Self> {
        if !friction.is_finite() || !(0.0..=1.0).contains(&friction) {
            return Err(crate::error::KeystoneError::invalid("friction must be in [0, 1]"));
        }
        self.friction = friction;
        Ok(self)
    }

    pub fn with_angular_friction(mut self, friction: f64) -> crate::error::Result<Self> {
        if !friction.is_finite() || !(0.0..=1.0).contains(&friction) {
            return Err(crate::error::KeystoneError::invalid("angular friction must be in [0, 1]"));
        }
        self.angular_friction = friction;
        Ok(self)
    }

    fn inverse_mass(&self) -> f64 { if self.mass == 0.0 { 0.0 } else { 1.0 / self.mass } }

    /// Diagonal inertia in body-local coordinates for the collision primitive.
    pub fn local_inertia(&self) -> crate::error::Result<Vec3> {
        if self.mass == 0.0 {
            return Ok(Vec3::ZERO);
        }
        let inertia = match self.collider {
            Collider::Sphere { radius } => {
                let scalar = 0.4 * self.mass * radius * radius;
                Vec3::new(scalar, scalar, scalar)
            }
            Collider::Box { half } => Vec3::new(
                self.mass * (half.y * half.y + half.z * half.z) / 3.0,
                self.mass * (half.x * half.x + half.z * half.z) / 3.0,
                self.mass * (half.x * half.x + half.y * half.y) / 3.0,
            ),
        };
        if [inertia.x, inertia.y, inertia.z].iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        {
            return Err(crate::error::KeystoneError::invalid("body inertia must be finite and positive"));
        }
        let inverse = Vec3::new(1.0 / inertia.x, 1.0 / inertia.y, 1.0 / inertia.z);
        if [inverse.x, inverse.y, inverse.z].iter().any(|value| !value.is_finite()) {
            return Err(crate::error::KeystoneError::invalid("body inertia must be safely invertible"));
        }
        Ok(inertia)
    }

    /// Apply the world-space inverse inertia tensor to a world-space torque.
    pub fn apply_inverse_inertia(
        &self,
        orientation: Quat,
        torque: Vec3,
    ) -> crate::error::Result<Vec3> {
        torque.require_finite("inertia torque")?;
        let orientation = orientation.normalized()?;
        if self.mass == 0.0 {
            return Ok(Vec3::ZERO);
        }
        let inertia = self.local_inertia()?;
        let local = orientation.conjugate().rotate(torque)?;
        let local_response = Vec3::new(
            local.x / inertia.x,
            local.y / inertia.y,
            local.z / inertia.z,
        );
        orientation.rotate(local_response)
    }
}

/// Angular velocity integrated into body orientation by the fixed-step solver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AngularVelocity(pub Vec3);

/// Body orientation used for world-space joint anchors and hinge axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orientation(pub Quat);

/// Optional velocity motor for a revolute joint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevoluteMotor {
    pub target_velocity: f64,
    pub max_torque: f64,
}

/// Signed relative-angle limits in radians, within `[-PI, PI]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevoluteLimits {
    pub min: f64,
    pub max: f64,
}

/// Optional angular spring toward a signed relative target angle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevoluteSpring {
    pub target_angle: f64,
    pub stiffness: f64,
    pub damping: f64,
    pub max_torque: f64,
}

/// A deterministic revolute joint between two body anchors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevoluteJoint {
    pub other: Entity,
    pub anchor_a: Vec3,
    pub anchor_b: Vec3,
    pub axis: Vec3,
    pub motor: Option<RevoluteMotor>,
    pub limits: Option<RevoluteLimits>,
    pub spring: Option<RevoluteSpring>,
    pub break_torque: Option<f64>,
}

impl RevoluteJoint {
    pub fn new(
        other: Entity,
        anchor_a: Vec3,
        anchor_b: Vec3,
        axis: Vec3,
    ) -> crate::error::Result<Self> {
        anchor_a.require_finite("revolute anchor_a")?;
        anchor_b.require_finite("revolute anchor_b")?;
        axis.require_finite("revolute axis")?;
        if axis.length_squared() < 1e-12 {
            return Err(crate::error::KeystoneError::invalid("revolute axis must be non-zero"));
        }
        Ok(Self {
            other,
            anchor_a,
            anchor_b,
            axis: axis.normalized(),
            motor: None,
            limits: None,
            spring: None,
            break_torque: None,
        })
    }

    pub fn with_motor(mut self, target_velocity: f64, max_torque: f64) -> crate::error::Result<Self> {
        if !target_velocity.is_finite() {
            return Err(crate::error::KeystoneError::invalid("revolute motor target must be finite"));
        }
        if !max_torque.is_finite() || max_torque < 0.0 {
            return Err(crate::error::KeystoneError::invalid("revolute motor torque must be finite and non-negative"));
        }
        self.motor = Some(RevoluteMotor { target_velocity, max_torque });
        Ok(self)
    }

    pub fn with_limits(mut self, min: f64, max: f64) -> crate::error::Result<Self> {
        if !min.is_finite() || !max.is_finite() || min > max {
            return Err(crate::error::KeystoneError::invalid("revolute limits must be finite and ordered"));
        }
        if min < -std::f64::consts::PI || max > std::f64::consts::PI {
            return Err(crate::error::KeystoneError::invalid("revolute limits must be within [-PI, PI]"));
        }
        self.limits = Some(RevoluteLimits { min, max });
        Ok(self)
    }

    pub fn with_spring(
        mut self,
        target_angle: f64,
        stiffness: f64,
        damping: f64,
        max_torque: f64,
    ) -> crate::error::Result<Self> {
        if !target_angle.is_finite()
            || target_angle < -std::f64::consts::PI
            || target_angle > std::f64::consts::PI
        {
            return Err(crate::error::KeystoneError::invalid("revolute spring target must be within [-PI, PI]"));
        }
        if !stiffness.is_finite() || stiffness < 0.0
            || !damping.is_finite() || damping < 0.0
            || !max_torque.is_finite() || max_torque < 0.0
        {
            return Err(crate::error::KeystoneError::invalid("revolute spring coefficients must be finite and non-negative"));
        }
        self.spring = Some(RevoluteSpring { target_angle, stiffness, damping, max_torque });
        Ok(self)
    }

    pub fn with_break_torque(mut self, torque: f64) -> crate::error::Result<Self> {
        if !torque.is_finite() || torque < 0.0 {
            return Err(crate::error::KeystoneError::invalid("revolute break torque must be finite and non-negative"));
        }
        self.break_torque = Some(torque);
        Ok(self)
    }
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
    pub joints: u64,
    pub manifold_points: u64,
}

impl PhysicsReport {
    pub fn to_json(&self) -> Value {
        json!({"steps": self.steps, "contacts": self.contacts, "resolved": self.resolved, "joints": self.joints, "manifold_points": self.manifold_points})
    }
}

/// Bounded persistent normal impulses keyed by sorted contact pairs.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ContactCache {
    impulses: BTreeMap<(Entity, Entity), f64>,
}

impl ContactCache {
    pub fn len(&self) -> usize {
        self.impulses.len()
    }

    pub fn impulse(&self, a: Entity, b: Entity) -> f64 {
        self.impulses.get(&contact_pair(a, b)).copied().unwrap_or(0.0)
    }

    fn impulse_pair(&self, pair: (Entity, Entity)) -> f64 {
        self.impulses.get(&pair).copied().unwrap_or(0.0)
    }

    fn insert_pair(&mut self, pair: (Entity, Entity), impulse: f64) {
        if !self.impulses.contains_key(&pair) && self.impulses.len() >= MAX_CONTACT_CACHE {
            if let Some(oldest) = self.impulses.keys().next().copied() {
                self.impulses.remove(&oldest);
            }
        }
        self.impulses.insert(pair, impulse);
    }

    fn retain_pairs(&mut self, active: &BTreeSet<(Entity, Entity)>) {
        self.impulses.retain(|pair, _| active.contains(pair));
    }
}

fn contact_pair(a: Entity, b: Entity) -> (Entity, Entity) {
    if a <= b { (a, b) } else { (b, a) }
}

const MAX_CONTACT_CACHE: usize = 64;

/// Broadphase pair: two entities whose bounding spheres overlap.
/// Deterministic candidate pairs from the spatial-grid broadphase.
///
/// The grid narrows candidates by bounding AABBs; the same bounding-sphere
/// reach test as the previous brute-force scan keeps solver contacts stable.
pub fn broadphase_pairs(world: &World) -> Vec<(Entity, Entity)> {
    let bodies = world.query::<PhysicsBody>();
    if bodies.len() < 2 { return Vec::new(); }
    let positions: BTreeMap<Entity, Vec3> = world.query::<Position>()
        .into_iter().map(|(entity, position)| (entity, position.0)).collect();
    let largest = bodies.iter().map(|(_, body)| body.collider.bounding_radius())
        .fold(0.0_f64, f64::max);
    let cell_size = (largest * 2.0).max(0.5);
    let Ok(mut grid) = SpatialGrid::new(cell_size) else { return Vec::new(); };
    for (entity, body) in bodies.iter() {
        let Some(position) = positions.get(entity) else { continue; };
        let radius = body.collider.bounding_radius();
        let Ok(bounds) = AABB::new(*position, Vec3::new(radius, radius, radius)) else { continue; };
        if grid.insert(*entity, bounds).is_err() { continue; }
    }
    let mut pairs = Vec::new();
    for (a, b) in grid.pairs() {
        let (Some(body_a), Some(body_b)) =
            (world.get::<PhysicsBody>(a), world.get::<PhysicsBody>(b)) else { continue; };
        let (Some(pos_a), Some(pos_b)) = (positions.get(&a), positions.get(&b)) else { continue; };
        let reach = body_a.collider.bounding_radius() + body_b.collider.bounding_radius();
        if (*pos_b - *pos_a).length_squared() <= reach * reach { pairs.push((a, b)); }
    }
    pairs.sort_by_key(|(a, b)| (a.0, b.0));
    pairs
}

fn overlapping_pairs(world: &World) -> Vec<(Entity, Entity)> {
    broadphase_pairs(world)
}

fn box_axes(orientation: Quat) -> Option<[Vec3; 3]> {
    Some([
        orientation.rotate(Vec3::RIGHT).ok()?,
        orientation.rotate(Vec3::UP).ok()?,
        orientation.rotate(Vec3::new(0.0, 0.0, 1.0)).ok()?,
    ])
}

fn projected_box_radius(half: Vec3, axes: &[Vec3; 3], axis: Vec3) -> f64 {
    half.x * axes[0].dot(axis).abs()
        + half.y * axes[1].dot(axis).abs()
        + half.z * axes[2].dot(axis).abs()
}

fn nearest_box_exit(half: Vec3, local: Vec3) -> Vec3 {
    let distances = [
        half.x - local.x.abs(),
        half.y - local.y.abs(),
        half.z - local.z.abs(),
    ];
    let mut axis = 0;
    for candidate in 1..3 {
        if distances[candidate] < distances[axis] {
            axis = candidate;
        }
    }
    let components = [local.x, local.y, local.z];
    let sign = if components[axis] < 0.0 { -1.0 } else { 1.0 };
    match axis {
        0 => Vec3::new(sign, 0.0, 0.0),
        1 => Vec3::new(0.0, sign, 0.0),
        _ => Vec3::new(0.0, 0.0, sign),
    }
}

#[derive(Debug, Clone, Copy)]
struct Contact {
    normal: Vec3,
    penetration: f64,
    point: Vec3,
}

fn box_support(center: Vec3, half: Vec3, axes: &[Vec3; 3], direction: Vec3) -> Vec3 {
    let extent = |projection: f64, half_extent: f64| {
        if projection > 1e-12 { half_extent }
        else if projection < -1e-12 { -half_extent }
        else { 0.0 }
    };
    let x = extent(axes[0].dot(direction), half.x);
    let y = extent(axes[1].dot(direction), half.y);
    let z = extent(axes[2].dot(direction), half.z);
    center + axes[0] * x + axes[1] * y + axes[2] * z
}

fn oriented_box_contact(
    position_a: Vec3,
    half_a: Vec3,
    axes_a: &[Vec3; 3],
    position_b: Vec3,
    half_b: Vec3,
    axes_b: &[Vec3; 3],
) -> Option<(Vec3, f64)> {
    let delta = position_b - position_a;
    let mut candidates = Vec::with_capacity(15);
    candidates.extend_from_slice(axes_a);
    candidates.extend_from_slice(axes_b);
    for first in axes_a {
        for second in axes_b {
            let cross = first.cross(*second);
            if cross.length_squared() > 1e-18 {
                candidates.push(cross.normalized());
            }
        }
    }
    let mut best: Option<(f64, Vec3)> = None;
    for axis in candidates {
        let overlap = projected_box_radius(half_a, axes_a, axis)
            + projected_box_radius(half_b, axes_b, axis)
            - delta.dot(axis).abs();
        if overlap <= 0.0 {
            return None;
        }
        if best.map_or(true, |(depth, _)| overlap < depth) {
            let normal = if delta.dot(axis) < 0.0 { axis * -1.0 } else { axis };
            best = Some((overlap, normal));
        }
    }
    best.map(|(depth, normal)| (normal, depth))
}

/// Narrowphase contact for spheres and oriented boxes.
fn contact(world: &World, a: Entity, b: Entity) -> Option<Contact> {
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
            Some(Contact { normal, penetration, point: pos_a + normal * ra })
        }
        (Collider::Sphere { radius }, Collider::Box { half }) => {
            let orientation = body_orientation(world, b)?;
            let local = orientation.conjugate().rotate(pos_a - pos_b).ok()?;
            let clamped = Vec3::new(
                local.x.clamp(-half.x, half.x),
                local.y.clamp(-half.y, half.y),
                local.z.clamp(-half.z, half.z),
            );
            let delta = local - clamped;
            let distance = delta.length();
            if distance >= radius { return None; }
            let local_normal = if distance > 1e-9 {
                delta * (-1.0 / distance)
            } else {
                nearest_box_exit(half, local) * -1.0
            };
            let normal = orientation.rotate(local_normal).ok()?;
            Some(Contact { normal, penetration: radius - distance, point: pos_a + normal * radius })
        }
        (Collider::Box { half: _ }, Collider::Sphere { radius: _ }) => {
            contact(world, b, a).map(|mut result| {
                result.normal = result.normal * -1.0;
                result
            })
        }
        (Collider::Box { half: half_a }, Collider::Box { half: half_b }) => {
            let (orientation_a, orientation_b) =
                (body_orientation(world, a)?, body_orientation(world, b)?);
            let (axes_a, axes_b) = (box_axes(orientation_a)?, box_axes(orientation_b)?);
            let (normal, penetration) =
                oriented_box_contact(pos_a, half_a, &axes_a, pos_b, half_b, &axes_b)?;
            let support_a = box_support(pos_a, half_a, &axes_a, normal);
            let support_b = box_support(pos_b, half_b, &axes_b, normal * -1.0);
            Some(Contact { normal, penetration, point: (support_a + support_b) * 0.5 })
        }
    }
}

fn contact_points(world: &World, a: Entity, b: Entity) -> Vec<Contact> {
    let Some(primary) = contact(world, a, b) else { return Vec::new(); };
    let (Some(body_a), Some(body_b)) = (world.get::<PhysicsBody>(a), world.get::<PhysicsBody>(b)) else {
        return vec![primary];
    };
    let (Collider::Box { half: half_a }, Collider::Box { half: half_b }) =
        (body_a.collider, body_b.collider) else { return vec![primary]; };
    let (Some(orientation_a), Some(orientation_b)) =
        (body_orientation(world, a), body_orientation(world, b)) else { return vec![primary]; };
    let (Some(axes_a), Some(axes_b)) = (box_axes(orientation_a), box_axes(orientation_b)) else {
        return vec![primary];
    };
    if !axes_a.iter().chain(axes_b.iter())
        .any(|axis| axis.dot(primary.normal).abs() > 0.99)
    {
        return vec![primary];
    }
    let mut tangents = axes_a.iter().chain(axes_b.iter())
        .filter(|axis| axis.dot(primary.normal).abs() < 0.99)
        .copied()
        .collect::<Vec<_>>();
    tangents.dedup_by(|left, right| left.dot(*right).abs() > 0.99);
    if tangents.len() < 2 {
        return vec![primary];
    }
    let (u, v) = (tangents[0], tangents[1]);
    let (Some(pos_a), Some(pos_b)) =
        (world.get::<Position>(a), world.get::<Position>(b)) else { return vec![primary]; };
    let delta = pos_b.0 - pos_a.0;
    if tangents.iter().any(|axis| delta.dot(*axis).abs() > 1e-6) {
        return vec![primary];
    }
    let interval = |axis: Vec3| {
        let center_a = pos_a.0.dot(axis);
        let center_b = pos_b.0.dot(axis);
        let radius_a = projected_box_radius(half_a, &axes_a, axis);
        let radius_b = projected_box_radius(half_b, &axes_b, axis);
        let low = (center_a - radius_a).max(center_b - radius_b);
        let high = (center_a + radius_a).min(center_b + radius_b);
        (high > low).then_some((low, high))
    };
    let (Some((u_low, u_high)), Some((v_low, v_high))) = (interval(u), interval(v)) else {
        return vec![primary];
    };
    let base = primary.normal * primary.point.dot(primary.normal);
    [(u_low, v_low), (u_high, v_low), (u_low, v_high), (u_high, v_high)]
        .iter()
        .map(|(cu, cv)| Contact {
            normal: primary.normal,
            penetration: primary.penetration,
            point: base + u * *cu + v * *cv,
        })
        .collect()
}

fn solve_jacobi_manifold(
    world: &mut World,
    a: Entity,
    b: Entity,
    points: &[Contact],
    cache: &mut ContactCache,
    report: &mut PhysicsReport,
) {
    let (Some(body_a), Some(body_b)) = (world.get::<PhysicsBody>(a).copied(), world.get::<PhysicsBody>(b).copied()) else {
        return;
    };
    let inv_a = body_a.inverse_mass();
    let inv_b = body_b.inverse_mass();
    if inv_a + inv_b == 0.0 { return; }
    let (Some(orientation_a), Some(orientation_b)) =
        (body_orientation(world, a), body_orientation(world, b)) else { return; };
    let (Some(pos_a), Some(pos_b)) =
        (world.get::<Position>(a).copied(), world.get::<Position>(b).copied()) else { return; };
    let va = world.get::<Velocity>(a).map(|v| v.0).unwrap_or(Vec3::ZERO);
    let vb = world.get::<Velocity>(b).map(|v| v.0).unwrap_or(Vec3::ZERO);
    let angular_a = world.get::<AngularVelocity>(a).map(|v| v.0).unwrap_or(Vec3::ZERO);
    let angular_b = world.get::<AngularVelocity>(b).map(|v| v.0).unwrap_or(Vec3::ZERO);
    let pair = contact_pair(a, b);
    let per_point = cache.impulse_pair(pair).max(0.0) / points.len() as f64;
    let mut linear_a = Vec3::ZERO;
    let mut linear_b = Vec3::ZERO;
    let mut spin_a = Vec3::ZERO;
    let mut spin_b = Vec3::ZERO;
    let mut accumulated = 0.0;
    for point in points {
        let lever_a = point.point - pos_a.0;
        let lever_b = point.point - pos_b.0;
        let closing = ((vb + angular_b.cross(lever_b)) - (va + angular_a.cross(lever_a)))
            .dot(point.normal);
        let arm_a = lever_a.cross(point.normal);
        let arm_b = lever_b.cross(point.normal);
        let (Ok(response_a), Ok(response_b)) = (
            body_a.apply_inverse_inertia(orientation_a, arm_a),
            body_b.apply_inverse_inertia(orientation_b, arm_b),
        ) else { return; };
        let effective = inv_a + inv_b + arm_a.dot(response_a) + arm_b.dot(response_b);
        if !effective.is_finite() || effective <= 0.0 { return; }
        let lambda = (per_point - (1.0 + body_a.restitution.min(body_b.restitution)) * closing / effective).max(0.0);
        let applied = lambda - per_point;
        let impulse = point.normal * applied;
        accumulated += lambda;
        linear_a = linear_a - impulse * inv_a;
        linear_b = linear_b + impulse * inv_b;
        if let (Ok(delta_a), Ok(delta_b)) = (
            body_a.apply_inverse_inertia(orientation_a, lever_a.cross(impulse * -inv_a)),
            body_b.apply_inverse_inertia(orientation_b, lever_b.cross(impulse * inv_b)),
        ) {
            spin_a = spin_a + delta_a;
            spin_b = spin_b + delta_b;
        }
    }
    cache.insert_pair(pair, accumulated);
    add_velocity(world, a, linear_a);
    add_velocity(world, b, linear_b);
    add_angular_velocity(world, a, spin_a);
    add_angular_velocity(world, b, spin_b);
    report.resolved += 1;
    report.manifold_points += points.len() as u64;
}

fn integrate_orientations(world: &mut World, dt: f64) {
    let moving: Vec<(Entity, Vec3)> = world.query2::<AngularVelocity, PhysicsBody>()
        .into_iter().filter_map(|(entity, angular, body)| {
            (body.mass > 0.0 && angular.0.x.is_finite() && angular.0.y.is_finite() && angular.0.z.is_finite())
                .then_some((entity, angular.0))
        }).collect();
    for (entity, angular) in moving {
        let speed = angular.length();
        if speed <= 1e-12 { continue; }
        let current = world.get::<Orientation>(entity).map(|value| value.0).unwrap_or(Quat::IDENTITY);
        let Ok(delta) = Quat::from_axis_angle(angular, speed * dt) else { continue; };
        let Ok(next) = (delta * current).normalized() else { continue; };
        world.insert(entity, Orientation(next));
    }
}

fn body_orientation(world: &World, entity: Entity) -> Option<Quat> {
    match world.get::<Orientation>(entity) {
        Some(orientation) => orientation.0.normalized().ok(),
        None => Some(Quat::IDENTITY),
    }
}

fn add_velocity(world: &mut World, entity: Entity, delta: Vec3) {
    if let Some(velocity) = world.get_mut::<Velocity>(entity) {
        velocity.0 = velocity.0 + delta;
    } else if delta.length_squared() > 0.0 {
        world.insert(entity, Velocity(delta));
    }
}

fn add_angular_velocity(world: &mut World, entity: Entity, delta: Vec3) {
    if let Some(angular) = world.get_mut::<AngularVelocity>(entity) {
        angular.0 = angular.0 + delta;
    } else if delta.length_squared() > 0.0 {
        world.insert(entity, AngularVelocity(delta));
    }
}

const LIMIT_RECOVERY_SPEED: f64 = 8.0;

fn signed_axis_angle(orientation_a: Quat, orientation_b: Quat, axis: Vec3) -> Option<f64> {
    let relative = orientation_a.conjugate() * orientation_b;
    let projection = relative.x * axis.x + relative.y * axis.y + relative.z * axis.z;
    let mut angle = 2.0 * projection.atan2(relative.w);
    if angle > std::f64::consts::PI {
        angle -= 2.0 * std::f64::consts::PI;
    } else if angle < -std::f64::consts::PI {
        angle += 2.0 * std::f64::consts::PI;
    }
    Some(angle)
}

fn wrapped_angle_error(current: f64, target: f64) -> f64 {
    let mut error = target - current;
    while error > std::f64::consts::PI {
        error -= 2.0 * std::f64::consts::PI;
    }
    while error < -std::f64::consts::PI {
        error += 2.0 * std::f64::consts::PI;
    }
    error
}

fn exceeds_break_torque(joint: &RevoluteJoint, impulse: f64, dt: f64) -> bool {
    if dt <= 0.0 || !dt.is_finite() {
        return false;
    }
    joint.break_torque.is_some_and(|threshold| {
        threshold.is_finite() && threshold >= 0.0 && impulse.abs() / dt > threshold
    })
}

fn joint_axial_deltas(
    body_a: PhysicsBody,
    body_b: PhysicsBody,
    orientation_a: Quat,
    orientation_b: Quat,
    axis: Vec3,
    impulse: f64,
) -> crate::error::Result<(Vec3, Vec3)> {
    Ok((
        body_a.apply_inverse_inertia(orientation_a, axis * -impulse)?,
        body_b.apply_inverse_inertia(orientation_b, axis * impulse)?,
    ))
}

fn solve_revolute_joints(world: &mut World, report: &mut PhysicsReport, dt: f64) {
    let joints: Vec<(Entity, RevoluteJoint)> = world.query::<RevoluteJoint>()
        .into_iter().map(|(entity, joint)| (entity, *joint)).collect();
    for (a, joint) in joints {
        let b = joint.other;
        let (body_a, body_b) = match (world.get::<PhysicsBody>(a), world.get::<PhysicsBody>(b)) {
            (Some(a), Some(b)) => (*a, *b),
            _ => continue,
        };
        let inv_a = body_a.inverse_mass();
        let inv_b = body_b.inverse_mass();
        let inv_sum = inv_a + inv_b;
        if inv_sum == 0.0 { continue; }
        let (Some(orientation_a), Some(orientation_b)) =
            (body_orientation(world, a), body_orientation(world, b)) else { continue; };
        let (Some(offset_a), Some(offset_b), Some(axis)) = (
            orientation_a.rotate(joint.anchor_a).ok(),
            orientation_b.rotate(joint.anchor_b).ok(),
            orientation_a.rotate(joint.axis).ok(),
        ) else { continue; };
        let (Some(position_a), Some(position_b)) =
            (world.get::<Position>(a).copied(), world.get::<Position>(b).copied()) else { continue; };
        let anchor_a = position_a.0 + offset_a;
        let anchor_b = position_b.0 + offset_b;
        let error = anchor_b - anchor_a;
        let correction = error * (0.8 / inv_sum);
        if let Some(position) = world.get_mut::<Position>(a) { position.0 = position.0 + correction * inv_a; }
        if let Some(position) = world.get_mut::<Position>(b) { position.0 = position.0 - correction * inv_b; }

        let angular_a = world.get::<AngularVelocity>(a).map(|value| value.0).unwrap_or(Vec3::ZERO);
        let angular_b = world.get::<AngularVelocity>(b).map(|value| value.0).unwrap_or(Vec3::ZERO);
        let velocity_a = world.get::<Velocity>(a).map(|value| value.0).unwrap_or(Vec3::ZERO);
        let velocity_b = world.get::<Velocity>(b).map(|value| value.0).unwrap_or(Vec3::ZERO);
        let anchor_velocity_a = velocity_a + angular_a.cross(offset_a);
        let anchor_velocity_b = velocity_b + angular_b.cross(offset_b);
        let impulse = (anchor_velocity_b - anchor_velocity_a) * (-1.0 / inv_sum);
        let anchor_torque_impulse = offset_a.cross(impulse * (-inv_a)).length()
            .max(offset_b.cross(impulse * inv_b).length());
        if exceeds_break_torque(&joint, anchor_torque_impulse, dt) {
            let _ = world.remove::<RevoluteJoint>(a);
            continue;
        }
        let (Ok(anchor_delta_a), Ok(anchor_delta_b)) = (
            body_a.apply_inverse_inertia(orientation_a, offset_a.cross(impulse * (-inv_a))),
            body_b.apply_inverse_inertia(orientation_b, offset_b.cross(impulse * inv_b)),
        ) else { continue; };
        add_velocity(world, a, impulse * (-inv_a));
        add_velocity(world, b, impulse * inv_b);
        add_angular_velocity(world, a, anchor_delta_a);
        add_angular_velocity(world, b, anchor_delta_b);

        // A revolute joint permits relative spin only around its hinge axis.
        // Solve the two perpendicular components with the combined world-space
        // inverse inertia instead of assuming an isotropic scalar response.
        let angular_a = world.get::<AngularVelocity>(a).map(|value| value.0).unwrap_or(Vec3::ZERO);
        let angular_b = world.get::<AngularVelocity>(b).map(|value| value.0).unwrap_or(Vec3::ZERO);
        let relative = angular_b - angular_a;
        let reference = if axis.x.abs() < 0.9 { Vec3::RIGHT } else { Vec3::UP };
        let u = axis.cross(reference).normalized();
        let v = axis.cross(u).normalized();
        let combined_inverse = |vector: Vec3| -> crate::error::Result<Vec3> {
            Ok(body_a.apply_inverse_inertia(orientation_a, vector)?
                + body_b.apply_inverse_inertia(orientation_b, vector)?)
        };
        if let (Ok(sum_u), Ok(sum_v)) = (combined_inverse(u), combined_inverse(v)) {
            let kuu = u.dot(sum_u);
            let kuv = u.dot(sum_v);
            let kvv = v.dot(sum_v);
            let determinant = kuu * kvv - kuv * kuv;
            if kuu > 0.0 && kvv > 0.0 && determinant > kuu * kvv * 1e-12 {
                let relative_u = relative.dot(u);
                let relative_v = relative.dot(v);
                let impulse_u = (-relative_u * kvv + kuv * relative_v) / determinant;
                let impulse_v = (-kuu * relative_v + kuv * relative_u) / determinant;
                let angular_impulse = u * impulse_u + v * impulse_v;
                if exceeds_break_torque(&joint, angular_impulse.length(), dt) {
                    let _ = world.remove::<RevoluteJoint>(a);
                    continue;
                }
                if let (Ok(delta_a), Ok(delta_b)) = (
                    body_a.apply_inverse_inertia(orientation_a, angular_impulse),
                    body_b.apply_inverse_inertia(orientation_b, angular_impulse),
                ) {
                    add_angular_velocity(world, a, delta_a * -1.0);
                    add_angular_velocity(world, b, delta_b);
                }
            }
        }

        // Optional motor and limits act on the remaining hinge-axis degree of
        // freedom using the same combined world-space inverse inertia.
        if let Ok(axis_response) = combined_inverse(axis) {
            let effective_axis = axis.dot(axis_response);
            if effective_axis.is_finite() && effective_axis > 0.0 {
                if let Some(motor) = joint.motor {
                    if dt.is_finite() && dt > 0.0
                        && motor.target_velocity.is_finite()
                        && motor.max_torque.is_finite()
                        && motor.max_torque >= 0.0
                    {
                        let angular_a = world.get::<AngularVelocity>(a).map(|value| value.0).unwrap_or(Vec3::ZERO);
                        let angular_b = world.get::<AngularVelocity>(b).map(|value| value.0).unwrap_or(Vec3::ZERO);
                        let speed = (angular_b - angular_a).dot(axis);
                        let max_impulse = motor.max_torque * dt;
                        if max_impulse.is_finite() {
                            let impulse = ((motor.target_velocity - speed) / effective_axis)
                                .clamp(-max_impulse, max_impulse);
                            if exceeds_break_torque(&joint, impulse, dt) {
                                let _ = world.remove::<RevoluteJoint>(a);
                                continue;
                            }
                            if let Ok((delta_a, delta_b)) = joint_axial_deltas(
                                body_a, body_b, orientation_a, orientation_b, axis, impulse,
                            ) {
                                add_angular_velocity(world, a, delta_a);
                                add_angular_velocity(world, b, delta_b);
                            }
                        }
                    }
                }
                if let Some(spring) = joint.spring {
                    if dt.is_finite() && dt > 0.0
                        && spring.target_angle.is_finite()
                        && spring.target_angle >= -std::f64::consts::PI
                        && spring.target_angle <= std::f64::consts::PI
                        && spring.stiffness.is_finite()
                        && spring.stiffness >= 0.0
                        && spring.damping.is_finite()
                        && spring.damping >= 0.0
                        && spring.max_torque.is_finite()
                        && spring.max_torque >= 0.0
                    {
                        let angular_a = world.get::<AngularVelocity>(a).map(|value| value.0).unwrap_or(Vec3::ZERO);
                        let angular_b = world.get::<AngularVelocity>(b).map(|value| value.0).unwrap_or(Vec3::ZERO);
                        let speed = (angular_b - angular_a).dot(axis);
                        let angle = signed_axis_angle(orientation_a, orientation_b, axis);
                        if let Some(angle) = angle {
                            let error = wrapped_angle_error(angle, spring.target_angle);
                            let torque = (spring.stiffness * error - spring.damping * speed)
                                .clamp(-spring.max_torque, spring.max_torque);
                            if torque.is_finite() {
                                let impulse = torque * dt;
                                if exceeds_break_torque(&joint, impulse, dt) {
                                    let _ = world.remove::<RevoluteJoint>(a);
                                    continue;
                                }
                                if let Ok((delta_a, delta_b)) = joint_axial_deltas(
                                    body_a, body_b, orientation_a, orientation_b, axis, impulse,
                                ) {
                                    add_angular_velocity(world, a, delta_a);
                                    add_angular_velocity(world, b, delta_b);
                                }
                            }
                        }
                    }
                }
                if let Some(limits) = joint.limits {
                    if dt.is_finite() && dt > 0.0
                        && limits.min.is_finite()
                        && limits.max.is_finite()
                        && limits.min <= limits.max
                        && limits.min >= -std::f64::consts::PI
                        && limits.max <= std::f64::consts::PI
                    {
                        let angular_a = world.get::<AngularVelocity>(a).map(|value| value.0).unwrap_or(Vec3::ZERO);
                        let angular_b = world.get::<AngularVelocity>(b).map(|value| value.0).unwrap_or(Vec3::ZERO);
                        let speed = (angular_b - angular_a).dot(axis);
                        let target = signed_axis_angle(orientation_a, orientation_b, axis).and_then(|angle| {
                            if angle < limits.min {
                                Some(((limits.min - angle) / dt).min(LIMIT_RECOVERY_SPEED))
                            } else if angle > limits.max {
                                Some(-((angle - limits.max) / dt).min(LIMIT_RECOVERY_SPEED))
                            } else if (angle - limits.min).abs() < 1e-9 && speed < 0.0 {
                                Some(0.0)
                            } else if (angle - limits.max).abs() < 1e-9 && speed > 0.0 {
                                Some(0.0)
                            } else {
                                None
                            }
                        });
                        if let Some(target) = target {
                            let impulse = (target - speed) / effective_axis;
                            if exceeds_break_torque(&joint, impulse, dt) {
                                let _ = world.remove::<RevoluteJoint>(a);
                                continue;
                            }
                            if let Ok((delta_a, delta_b)) = joint_axial_deltas(
                                body_a, body_b, orientation_a, orientation_b, axis, impulse,
                            ) {
                                add_angular_velocity(world, a, delta_a);
                                add_angular_velocity(world, b, delta_b);
                            }
                        }
                    }
                }
            }
        }
        report.joints += 1;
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

        // 3. Integrate dynamic-body orientation from angular velocity.
        integrate_orientations(world, dt);

        // 4. Detect and resolve contacts in stable order.
        let pairs = overlapping_pairs(world);
        let mut report = world.resource::<PhysicsReport>().copied().unwrap_or_default();
        report.steps += 1;
        report.contacts += pairs.len() as u64;
        let mut contact_cache = world.resource::<ContactCache>().cloned().unwrap_or_default();
        let mut active_pairs = BTreeSet::new();
        for (a, b) in pairs {
            let points = contact_points(world, a, b);
            if points.is_empty() { continue; }
            let pair_key = contact_pair(a, b);
            active_pairs.insert(pair_key);
            if points.len() > 1 {
                solve_jacobi_manifold(world, a, b, &points, &mut contact_cache, &mut report);
                continue;
            }
            let Contact { normal, penetration, point } = points[0];
            let (body_a, body_b) = match (world.get::<PhysicsBody>(a), world.get::<PhysicsBody>(b)) {
                (Some(x), Some(y)) => (*x, *y),
                _ => continue,
            };
            let inv_a = body_a.inverse_mass();
            let inv_b = body_b.inverse_mass();
            let inv_sum = inv_a + inv_b;
            if inv_sum == 0.0 { continue; }
            let (Some(orientation_a), Some(orientation_b)) =
                (body_orientation(world, a), body_orientation(world, b)) else { continue; };
            let (Some(position_a), Some(position_b)) =
                (world.get::<Position>(a).copied(), world.get::<Position>(b).copied()) else { continue; };
            let lever_a = point - position_a.0;
            let lever_b = point - position_b.0;
            let cached_impulse = contact_cache.impulse_pair(pair_key).max(0.0);

            // Positional correction prevents sinking.
            let correction = normal * (penetration / inv_sum * 0.8);
            if let Some(p) = world.get_mut::<Position>(a) { p.0 = p.0 - correction * inv_a; }
            if let Some(p) = world.get_mut::<Position>(b) { p.0 = p.0 + correction * inv_b; }

            // Sequential impulse along the contact normal, including the
            // rotational effective mass at the deterministic contact point.
            let mut va = world.get::<Velocity>(a).map(|v| v.0).unwrap_or(Vec3::ZERO);
            let mut vb = world.get::<Velocity>(b).map(|v| v.0).unwrap_or(Vec3::ZERO);
            let angular_a = world.get::<AngularVelocity>(a).map(|v| v.0).unwrap_or(Vec3::ZERO);
            let angular_b = world.get::<AngularVelocity>(b).map(|v| v.0).unwrap_or(Vec3::ZERO);
            let warm_vector = normal * cached_impulse;
            va = va - warm_vector * inv_a;
            vb = vb + warm_vector * inv_b;
            let (Ok(mut delta_angular_a), Ok(mut delta_angular_b)) = (
                body_a.apply_inverse_inertia(
                    orientation_a,
                    lever_a.cross(warm_vector * -inv_a),
                ),
                body_b.apply_inverse_inertia(
                    orientation_b,
                    lever_b.cross(warm_vector * inv_b),
                ),
            ) else { continue; };
            let contact_velocity_a = va + (angular_a + delta_angular_a).cross(lever_a);
            let contact_velocity_b = vb + (angular_b + delta_angular_b).cross(lever_b);
            let closing = (contact_velocity_b - contact_velocity_a).dot(normal);
            let angular_lever_a = lever_a.cross(normal);
            let angular_lever_b = lever_b.cross(normal);
            let (Ok(response_a), Ok(response_b)) = (
                body_a.apply_inverse_inertia(orientation_a, angular_lever_a),
                body_b.apply_inverse_inertia(orientation_b, angular_lever_b),
            ) else { continue; };
            let effective_mass = inv_sum
                + angular_lever_a.dot(response_a)
                + angular_lever_b.dot(response_b);
            if !effective_mass.is_finite() || effective_mass <= 0.0 { continue; }
            let correction_lambda = -(1.0 + body_a.restitution.min(body_b.restitution))
                * closing / effective_mass;
            let accumulated = (cached_impulse + correction_lambda).max(0.0);
            let impulse = accumulated - cached_impulse;
            contact_cache.insert_pair(pair_key, accumulated);
            let impulse_vector = normal * impulse;
            va = va - impulse_vector * inv_a;
            vb = vb + impulse_vector * inv_b;
            let (Ok(normal_delta_a), Ok(normal_delta_b)) = (
                body_a.apply_inverse_inertia(
                    orientation_a,
                    lever_a.cross(impulse_vector * -inv_a),
                ),
                body_b.apply_inverse_inertia(
                    orientation_b,
                    lever_b.cross(impulse_vector * inv_b),
                ),
            ) else { continue; };
            delta_angular_a = delta_angular_a + normal_delta_a;
            delta_angular_b = delta_angular_b + normal_delta_b;

            // Coulomb friction opposes tangential slip and is capped by the
            // normal impulse. The geometric mean combines authored coefficients.
            let relative = vb - va;
            let tangent = relative - normal * relative.dot(normal);
            let tangent_speed = tangent.length();
            let friction = (body_a.friction * body_b.friction).sqrt();
            if tangent_speed > 1e-12 && friction > 0.0 {
                let magnitude = (tangent_speed / inv_sum).min(friction * accumulated);
                let friction_impulse = tangent * (-magnitude / tangent_speed);
                va = va - friction_impulse * inv_a;
                vb = vb + friction_impulse * inv_b;
            }

            // Optional angular friction damps contact-point tangential velocity
            // using the same world inverse inertia tensors.
            let angular_friction = (body_a.angular_friction * body_b.angular_friction).sqrt();
            if angular_friction > 0.0 {
                let contact_a = va + (angular_a + delta_angular_a).cross(lever_a);
                let contact_b = vb + (angular_b + delta_angular_b).cross(lever_b);
                let relative_contact = contact_b - contact_a;
                let tangential = relative_contact - normal * relative_contact.dot(normal);
                let tangential_speed = tangential.length();
                if tangential_speed > 1e-12 {
                    let direction = tangential * (1.0 / tangential_speed);
                    let lever_a_tangent = lever_a.cross(direction);
                    let lever_b_tangent = lever_b.cross(direction);
                    let (Ok(response_a), Ok(response_b)) = (
                        body_a.apply_inverse_inertia(orientation_a, lever_a_tangent),
                        body_b.apply_inverse_inertia(orientation_b, lever_b_tangent),
                    ) else { continue; };
                    let effective = inv_sum
                        + lever_a_tangent.dot(response_a)
                        + lever_b_tangent.dot(response_b);
                    if effective.is_finite() && effective > 0.0 {
                        let magnitude = (-tangential_speed / effective)
                            .clamp(-angular_friction * accumulated, angular_friction * accumulated);
                        let friction_vector = direction * magnitude;
                        va = va - friction_vector * inv_a;
                        vb = vb + friction_vector * inv_b;
                        if let (Ok(delta_a), Ok(delta_b)) = (
                            body_a.apply_inverse_inertia(
                                orientation_a,
                                lever_a.cross(friction_vector * -inv_a),
                            ),
                            body_b.apply_inverse_inertia(
                                orientation_b,
                                lever_b.cross(friction_vector * inv_b),
                            ),
                        ) {
                            delta_angular_a = delta_angular_a + delta_a;
                            delta_angular_b = delta_angular_b + delta_b;
                        }
                    }
                }
            }
            if let Some(v) = world.get_mut::<Velocity>(a) { v.0 = va; }
            if let Some(v) = world.get_mut::<Velocity>(b) { v.0 = vb; }
            add_angular_velocity(world, a, delta_angular_a);
            add_angular_velocity(world, b, delta_angular_b);
            report.resolved += 1;
        }
        contact_cache.retain_pairs(&active_pairs);
        world.insert_resource(contact_cache);
        solve_revolute_joints(world, &mut report, dt);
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
    fn box_box_contact_uses_the_minimum_overlap_axis() {
        let mut world = world_with_bodies();
        let a = world.spawn_with(Position(Vec3::ZERO));
        world.insert(a, PhysicsBody::new(Collider::box_(Vec3::new(1.0, 1.0, 1.0)).unwrap(), 1.0, 0.0).unwrap());
        // 1.5 apart with half extents of 1: overlap is 2.0 on x/z but only 0.5 on y.
        let b = world.spawn_with(Position(Vec3::new(0.0, 1.5, 0.0)));
        world.insert(b, PhysicsBody::new(Collider::box_(Vec3::new(1.0, 1.0, 1.0)).unwrap(), 1.0, 0.0).unwrap());

        let result = contact(&world, a, b).expect("overlapping boxes must produce a contact");
        assert_eq!(result.penetration, 0.5);
        assert_eq!(result.normal, Vec3::UP, "normal must point from a to b on the shallowest axis");
        let reverse = contact(&world, b, a).unwrap();
        assert_eq!(reverse.normal, Vec3::new(0.0, -1.0, 0.0));
        assert_eq!(reverse.penetration, 0.5);
    }

    #[test]
    fn separated_boxes_have_no_contact() {
        let mut world = world_with_bodies();
        let a = world.spawn_with(Position(Vec3::ZERO));
        world.insert(a, PhysicsBody::new(Collider::box_(Vec3::new(1.0, 1.0, 1.0)).unwrap(), 1.0, 0.0).unwrap());
        let b = world.spawn_with(Position(Vec3::new(2.5, 0.0, 0.0)));
        world.insert(b, PhysicsBody::new(Collider::box_(Vec3::new(1.0, 1.0, 1.0)).unwrap(), 1.0, 0.0).unwrap());
        assert!(contact(&world, a, b).is_none(), "touching-at-distance boxes must not contact");
    }

    #[test]
    fn boxes_collide_and_separate_along_the_shallow_axis() {
        let mut world = world_with_bodies();
        let a = world.spawn_with(Position(Vec3::new(0.0, 0.0, 0.0)));
        world.insert(a, Velocity(Vec3::new(1.0, 0.0, 0.0)));
        world.insert(a, PhysicsBody::new(Collider::box_(Vec3::new(0.5, 0.5, 0.5)).unwrap(), 1.0, 1.0).unwrap());
        let b = world.spawn_with(Position(Vec3::new(0.8, 0.0, 0.0)));
        world.insert(b, Velocity(Vec3::new(-1.0, 0.0, 0.0)));
        world.insert(b, PhysicsBody::new(Collider::box_(Vec3::new(0.5, 0.5, 0.5)).unwrap(), 1.0, 1.0).unwrap());
        let mut schedule = Schedule::new();
        schedule.add(PhysicsSystem);
        schedule.run(&mut world);
        let report = world.resource::<PhysicsReport>().unwrap();
        assert_eq!(report.contacts, 1);
        assert_eq!(report.resolved, 1);
        assert!(world.get::<Velocity>(a).unwrap().0.x < 0.0, "first box must reverse");
        assert!(world.get::<Velocity>(b).unwrap().0.x > 0.0, "second box must reverse");
    }

    #[test]
    fn many_bodies_step_within_a_generous_time_bound() {
        let mut world = world_with_bodies();
        for index in 0..300 {
            let entity = world.spawn_with(Position(Vec3::new(
                (index % 20) as f64 * 0.7,
                (index / 20) as f64 * 0.7,
                0.0,
            )));
            world.insert(entity, PhysicsBody::new(Collider::sphere(0.4).unwrap(), 1.0, 0.5).unwrap());
        }
        let mut schedule = Schedule::new();
        schedule.add(PhysicsSystem);
        let started = std::time::Instant::now();
        schedule.run(&mut world);
        let elapsed = started.elapsed();
        println!("PHYSICS_300: {} in {:?}", elapsed.as_secs_f64() * 1000.0, elapsed);
        assert!(elapsed.as_secs() < 5, "300 bodies must not take seconds");
        assert!(world.resource::<PhysicsReport>().unwrap().contacts > 0);
    }

    #[test]
    fn validation_rejects_bad_shapes() {
        assert!(Collider::sphere(0.0).is_err());
        assert!(Collider::box_(Vec3::new(1.0, 0.0, 1.0)).is_err());
        assert!(PhysicsBody::new(Collider::sphere(1.0).unwrap(), -1.0, 0.0).is_err());
        assert!(PhysicsBody::new(Collider::sphere(1.0).unwrap(), 1.0, 2.0).is_err());
    }
}

/// A normalized ray used for deterministic physics queries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsRay {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl PhysicsRay {
    pub fn new(origin: Vec3, direction: Vec3) -> Result<Self> {
        origin.require_finite("ray origin")?;
        direction.require_finite("ray direction")?;
        if direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("ray direction must be non-zero"));
        }
        Ok(Self { origin, direction: direction.normalized() })
    }
}

/// A deterministic hit against one rigid-body collider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsRayHit {
    pub entity: Entity,
    pub distance: f64,
    pub point: Vec3,
    pub normal: Vec3,
}

/// Return the nearest rigid-body hit for a ray, if any.
pub fn raycast(
    world: &World,
    ray: PhysicsRay,
    max_distance: f64,
    ignore: Option<&BTreeSet<Entity>>,
) -> Result<Option<PhysicsRayHit>> {
    Ok(raycast_all(world, ray, max_distance, ignore)?.into_iter().next())
}

/// Return every rigid-body hit sorted by distance then entity id.
pub fn raycast_all(
    world: &World,
    ray: PhysicsRay,
    max_distance: f64,
    ignore: Option<&BTreeSet<Entity>>,
) -> Result<Vec<PhysicsRayHit>> {
    if !max_distance.is_finite() || max_distance < 0.0 {
        return Err(KeystoneError::invalid("ray max distance must be finite and non-negative"));
    }
    let mut hits = Vec::new();
    for (entity, position, body) in world.query2::<Position, PhysicsBody>() {
        if ignore.is_some_and(|ids| ids.contains(&entity)) {
            continue;
        }
        let orientation = body_orientation(world, entity).unwrap_or(Quat::IDENTITY);
        let contact = match body.collider {
            Collider::Sphere { radius } => sphere_hit(ray, position.0, radius),
            Collider::Box { half } => box_hit(ray, position.0, half, orientation)?,
        };
        if let Some((distance, normal)) = contact {
            if distance >= 0.0 && distance <= max_distance {
                hits.push(PhysicsRayHit {
                    entity,
                    distance,
                    point: ray.origin + ray.direction * distance,
                    normal,
                });
            }
        }
    }
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance).then_with(|| a.entity.cmp(&b.entity)));
    Ok(hits)
}

fn sphere_hit(ray: PhysicsRay, center: Vec3, radius: f64) -> Option<(f64, Vec3)> {
    let offset = ray.origin - center;
    let projection = offset.dot(ray.direction);
    let discriminant = projection * projection - (offset.length_squared() - radius * radius);
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    let mut distance = -projection - root;
    if distance < 0.0 {
        distance = -projection + root;
    }
    if distance < 0.0 {
        return None;
    }
    let point = ray.origin + ray.direction * distance;
    let normal = if (point - center).length_squared() < 1e-18 {
        -ray.direction
    } else {
        (point - center).normalized()
    };
    Some((distance, normal))
}

fn box_hit(ray: PhysicsRay, center: Vec3, half: Vec3, orientation: Quat) -> Result<Option<(f64, Vec3)>> {
    let inverse = orientation.conjugate();
    let local_origin = inverse.rotate(ray.origin - center)?;
    let local_direction = inverse.rotate(ray.direction)?;
    let axes = [
        (half.x, local_origin.x, local_direction.x),
        (half.y, local_origin.y, local_direction.y),
        (half.z, local_origin.z, local_direction.z),
    ];
    let mut near = f64::NEG_INFINITY;
    let mut far = f64::INFINITY;
    let mut local_normal = Vec3::ZERO;
    for (axis, (extent, origin, direction)) in axes.iter().enumerate() {
        if direction.abs() < 1e-12 {
            if origin.abs() > *extent {
                return Ok(None);
            }
            continue;
        }
        let inverse_direction = 1.0 / direction;
        let mut low = (-extent - origin) * inverse_direction;
        let mut high = (extent - origin) * inverse_direction;
        let mut sign = -1.0;
        if low > high {
            std::mem::swap(&mut low, &mut high);
            sign = 1.0;
        }
        if low > near {
            near = low;
            local_normal = match axis {
                0 => Vec3::new(sign, 0.0, 0.0),
                1 => Vec3::new(0.0, sign, 0.0),
                _ => Vec3::new(0.0, 0.0, sign),
            };
        }
        if high < far {
            far = high;
        }
        if near > far {
            return Ok(None);
        }
    }
    let distance = if near >= 0.0 { near } else { far };
    if distance < 0.0 {
        return Ok(None);
    }
    Ok(Some((distance, orientation.rotate(local_normal)?)))
}

/// Entities whose collider contains a point, sorted by entity id.
pub fn overlap_point(
    world: &World,
    point: Vec3,
    ignore: Option<&BTreeSet<Entity>>,
) -> Result<Vec<Entity>> {
    point.require_finite("overlap point")?;
    collect_overlaps(world, ignore, |body, center, orientation| {
        match body.collider {
            Collider::Sphere { radius } => Ok((point - center).length_squared() <= radius * radius),
            Collider::Box { half } => {
                let local = orientation.conjugate().rotate(point - center)?;
                Ok(local.x.abs() <= half.x && local.y.abs() <= half.y && local.z.abs() <= half.z)
            }
        }
    })
}

/// Entities whose collider touches a sphere, sorted by entity id.
pub fn overlap_sphere(
    world: &World,
    center: Vec3,
    radius: f64,
    ignore: Option<&BTreeSet<Entity>>,
) -> Result<Vec<Entity>> {
    center.require_finite("overlap sphere center")?;
    if !radius.is_finite() || radius <= 0.0 {
        return Err(KeystoneError::invalid("overlap sphere radius must be finite and positive"));
    }
    collect_overlaps(world, ignore, |body, body_center, orientation| {
        match body.collider {
            Collider::Sphere { radius: body_radius } => {
                let reach = radius + body_radius;
                Ok((center - body_center).length_squared() <= reach * reach)
            }
            Collider::Box { half } => {
                let local = orientation.conjugate().rotate(center - body_center)?;
                let closest = Vec3::new(
                    local.x.clamp(-half.x, half.x),
                    local.y.clamp(-half.y, half.y),
                    local.z.clamp(-half.z, half.z),
                );
                Ok((local - closest).length_squared() <= radius * radius)
            }
        }
    })
}

fn collect_overlaps<F>(
    world: &World,
    ignore: Option<&BTreeSet<Entity>>,
    mut test: F,
) -> Result<Vec<Entity>>
where
    F: FnMut(&PhysicsBody, Vec3, Quat) -> Result<bool>,
{
    let mut found = Vec::new();
    for (entity, position, body) in world.query2::<Position, PhysicsBody>() {
        if ignore.is_some_and(|ids| ids.contains(&entity)) {
            continue;
        }
        let orientation = body_orientation(world, entity).unwrap_or(Quat::IDENTITY);
        if test(body, position.0, orientation)? {
            found.push(entity);
        }
    }
    found.sort_unstable();
    Ok(found)
}
