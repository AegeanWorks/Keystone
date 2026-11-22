//! AABB character movement with gravity and collision response.
//! Port of `keystone.character`.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::AABB;

const AXES: [usize; 3] = [0, 1, 2];

fn component(vector: Vec3, axis: usize) -> f64 {
    vector.as_array()[axis]
}

fn with_axis(vector: Vec3, axis: usize, value: f64) -> Vec3 {
    let mut values = vector.as_array();
    values[axis] = value;
    Vec3::new(values[0], values[1], values[2])
}

fn other_axes_overlap(position: Vec3, half: Vec3, box_: AABB, axis: usize) -> bool {
    let p = position.as_array();
    let h = half.as_array();
    let center = box_.center.as_array();
    let extents = box_.half_extents.as_array();
    for other in AXES {
        if other == axis { continue; }
        if (p[other] - center[other]).abs() > h[other] + extents[other] { return false; }
    }
    true
}

/// An axis-aligned character body with velocity and ground state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterBody {
    pub position: Vec3,
    pub half_extents: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
}

impl Default for CharacterBody {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            half_extents: Vec3::new(0.35, 0.9, 0.35),
            velocity: Vec3::ZERO,
            on_ground: false,
        }
    }
}

impl CharacterBody {
    pub fn new(position: Vec3, half_extents: Vec3, velocity: Vec3, on_ground: bool) -> Result<Self> {
        position.require_finite("character position")?;
        half_extents.require_finite("character half extents")?;
        velocity.require_finite("character velocity")?;
        if half_extents.as_array().iter().any(|value| *value < 0.0) {
            return Err(KeystoneError::invalid("character half extents must be non-negative"));
        }
        Ok(Self { position, half_extents, velocity, on_ground })
    }

    pub fn box_(self) -> AABB {
        AABB::new(self.position, self.half_extents).expect("validated body")
    }
}

/// Resolve horizontal wish velocity and gravity against static AABBs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterController {
    pub gravity: f64,
    pub skin: f64,
    pub slope_rise: f64,
    pub slope_run: f64,
    pub step_height: f64,
}

impl Default for CharacterController {
    fn default() -> Self {
        Self { gravity: 24.0, skin: 1e-4, slope_rise: 0.55, slope_run: 1.0, step_height: 0.45 }
    }
}

impl CharacterController {
    pub fn new(gravity: f64, skin: f64, slope_rise: f64, slope_run: f64, step_height: f64) -> Result<Self> {
        if gravity < 0.0 || !gravity.is_finite() { return Err(KeystoneError::invalid("gravity must be non-negative")); }
        if skin < 0.0 || !skin.is_finite() { return Err(KeystoneError::invalid("skin must be non-negative")); }
        if slope_rise < 0.0 || !slope_rise.is_finite() { return Err(KeystoneError::invalid("slope rise must be non-negative")); }
        if slope_run <= 0.0 || !slope_run.is_finite() { return Err(KeystoneError::invalid("slope run must be positive")); }
        if step_height < 0.0 || !step_height.is_finite() { return Err(KeystoneError::invalid("step height must be non-negative")); }
        Ok(Self { gravity, skin, slope_rise, slope_run, step_height })
    }

    /// Advance one step; horizontal speed is the wish velocity, vertical is body velocity.
    pub fn step(
        &self, body: &CharacterBody, wish_velocity: Vec3, dt: f64,
        colliders: &[AABB], platform_velocity: Option<Vec3>,
    ) -> Result<CharacterBody> {
        wish_velocity.require_finite("wish velocity")?;
        if let Some(platform) = platform_velocity { platform.require_finite("platform velocity")?; }
        if !dt.is_finite() || dt <= 0.0 { return Err(KeystoneError::invalid("dt must be positive")); }
        let carry = platform_velocity.unwrap_or(Vec3::ZERO);
        let mut position = body.position;
        if body.on_ground && carry.as_array().iter().any(|value| value.abs() >= 1e-12) {
            let (next, _) = self.move_axis(position, body.half_extents, 0, carry.x * dt, colliders);
            position = next;
            let (next, _) = self.move_axis(position, body.half_extents, 2, carry.z * dt, colliders);
            position = next;
            let (next, _) = self.move_axis(position, body.half_extents, 1, carry.y * dt, colliders);
            position = next;
        }
        let horizontal = Vec3::new(wish_velocity.x, 0.0, wish_velocity.z);
        let vertical = body.velocity.y - self.gravity * dt;
        let before = position;
        let (next, hit_x) = self.move_axis(position, body.half_extents, 0, horizontal.x * dt, colliders);
        position = next;
        let (next, hit_z) = self.move_axis(position, body.half_extents, 2, horizontal.z * dt, colliders);
        position = next;
        if hit_x || hit_z {
            let remaining_x = before.x + horizontal.x * dt - position.x;
            let remaining_z = before.z + horizontal.z * dt - position.z;
            if let Some(stepped) = self.try_step_up(position, body.half_extents, remaining_x, remaining_z, colliders) {
                position = stepped;
            }
        }
        let (next, hit_y) = self.move_axis(position, body.half_extents, 1, vertical * dt, colliders);
        position = next;
        let mut grounded = hit_y && vertical <= 0.0;
        if !grounded && body.on_ground && vertical.abs() < 1e-12 {
            let (_, support) = self.move_axis(position, body.half_extents, 1,
                -self.skin * 2.0_f64.max(1e-6), colliders);
            grounded = support;
        }
        // Recompute horizontal hit flags against the settled position for velocity.
        let settled_hit_x = (position.x - before.x).abs() + 1e-9 < (horizontal.x * dt).abs();
        let settled_hit_z = (position.z - before.z).abs() + 1e-9 < (horizontal.z * dt).abs();
        CharacterBody::new(
            position, body.half_extents,
            Vec3::new(
                if settled_hit_x { 0.0 } else { horizontal.x },
                if hit_y { 0.0 } else { vertical },
                if settled_hit_z { 0.0 } else { horizontal.z },
            ),
            grounded,
        )
    }

    fn try_step_up(
        &self, position: Vec3, half: Vec3, amount_x: f64, amount_z: f64, colliders: &[AABB],
    ) -> Option<Vec3> {
        if self.step_height < 1e-12 { return None; }
        let base_y = position.y;
        let (raised, blocked_above) = self.move_axis(position, half, 1, self.step_height, colliders);
        if blocked_above { return None; }
        let (moved, _) = self.move_axis(raised, half, 0, amount_x, colliders);
        let (moved, _) = self.move_axis(moved, half, 2, amount_z, colliders);
        let run = (moved.x - raised.x).abs() + (moved.z - raised.z).abs();
        if run < 1e-9 { return None; }
        let (settled, _) = self.move_axis(moved, half, 1, -self.step_height, colliders);
        let rise = settled.y - base_y;
        if rise <= 1e-9 { return None; }
        let limit = self.slope_rise * (run / self.slope_run + 1.0);
        if rise > limit + 1e-9 { return None; }
        Some(settled)
    }

    fn move_axis(
        &self, position: Vec3, half: Vec3, axis: usize, amount: f64, colliders: &[AABB],
    ) -> (Vec3, bool) {
        if amount.abs() < 1e-12 { return (position, false); }
        let start = component(position, axis);
        let mut end = start + amount;
        let mut hit = false;
        let h = half.as_array();
        for box_ in colliders {
            if !other_axes_overlap(position, half, *box_, axis) { continue; }
            let low = component(box_.low(), axis) - h[axis];
            let high = component(box_.high(), axis) + h[axis];
            if low < start && start < high {
                if start - low <= high - start { end = low - self.skin; }
                else { end = high + self.skin; }
                hit = true;
            } else if amount > 0.0 {
                if end >= low && start <= low + self.skin {
                    end = end.min(low - self.skin);
                    hit = true;
                }
            } else if end <= high && start >= high - self.skin {
                end = end.max(high + self.skin);
                hit = true;
            }
        }
        (with_axis(position, axis, end), hit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gravity_and_ground_contact() {
        let floor = AABB::new(Vec3::new(0.0, -1.0, 0.0), Vec3::new(5.0, 0.5, 5.0)).unwrap();
        let body = CharacterBody::default();
        let controller = CharacterController::default();
        let next = controller.step(&body, Vec3::ZERO, 0.1, &[floor], None).unwrap();
        assert!(next.on_ground);
        assert!((next.position.y - 0.4001).abs() < 1e-6);
    }

    #[test]
    fn horizontal_collision_stops_velocity() {
        let wall = AABB::new(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.5, 2.0, 2.0)).unwrap();
        let body = CharacterBody::default();
        let controller = CharacterController::default();
        let next = controller.step(&body, Vec3::new(5.0, 0.0, 0.0), 0.5, &[wall], None).unwrap();
        assert!(next.position.x < 1.2);
        assert_eq!(next.velocity.x, 0.0);
    }

    #[test]
    fn validation() {
        assert!(CharacterController::new(-1.0, 0.0, 0.5, 1.0, 0.4).is_err());
        assert!(CharacterBody::new(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0), Vec3::ZERO, false).is_err());
    }
}
