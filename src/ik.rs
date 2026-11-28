//! Deterministic two-bone inverse kinematics.
//!
//! Unlike the keyframe-only animation path, this module solves a limb from a
//! world-space target: a pole vector picks the bend plane, bone lengths are
//! preserved under reach and joint-limit clamping, and every branch is pure
//! f64 arithmetic so replay hashes stay stable.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::scene::Transform;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const EPS: f64 = 1e-12;

/// Lengths of the upper and lower bone; both must be positive and finite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoneChain {
    pub upper: f64,
    pub lower: f64,
}

impl BoneChain {
    pub fn new(upper: f64, lower: f64) -> Result<Self> {
        if !upper.is_finite() || !lower.is_finite() || upper <= 0.0 || lower <= 0.0 {
            return Err(KeystoneError::invalid("bone lengths must be positive and finite"));
        }
        Ok(Self { upper, lower })
    }

    /// Shortest distance the end effector can reach by folding the chain.
    pub fn min_reach(&self) -> f64 { (self.upper - self.lower).abs() }

    /// Longest distance the end effector can reach with a straight chain.
    pub fn max_reach(&self) -> f64 { self.upper + self.lower }
}

/// Inclusive interior bend-angle limits at the joint, in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointLimits {
    pub min_bend: f64,
    pub max_bend: f64,
}

impl JointLimits {
    /// Full freedom: the joint may fold completely or straighten completely.
    pub fn full() -> Self { Self { min_bend: 0.0, max_bend: std::f64::consts::PI } }

    pub fn new(min_bend: f64, max_bend: f64) -> Result<Self> {
        let valid = |angle: f64| angle.is_finite() && (0.0..=std::f64::consts::PI).contains(&angle);
        if !valid(min_bend) || !valid(max_bend) || min_bend > max_bend {
            return Err(KeystoneError::invalid(
                "joint bend limits must be ordered and within [0, PI]"));
        }
        Ok(Self { min_bend, max_bend })
    }
}

/// Result of an IK solve. The end field is the effector position actually
/// achieved; it may differ from the requested target when a clamp applies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IkSolution {
    pub joint: Vec3,
    pub end: Vec3,
    pub bend: f64,
    pub distance: f64,
    pub reach_clamped: bool,
    pub limit_clamped: bool,
}

impl IkSolution {
    pub fn report(&self) -> Value {
        let round = |value: f64| (value * 1e6).round() / 1e6;
        json!({
            "joint": self.joint.as_array(),
            "end": self.end.as_array(),
            "bend": round(self.bend),
            "distance": round(self.distance),
            "reach_clamped": self.reach_clamped,
            "limit_clamped": self.limit_clamped,
        })
    }
}

/// A stable direction perpendicular to dir, biased toward hint.
/// Collinear hints fall back to a deterministic axis choice, never randomness.
fn perpendicular(dir: Vec3, hint: Vec3) -> Result<Vec3> {
    let offset = hint - dir * hint.dot(dir);
    if offset.length_squared() > EPS {
        return Ok(offset.normalized());
    }
    let candidate = if dir.x.abs() < 0.9 { Vec3::RIGHT } else { Vec3::UP };
    let fallback = dir.cross(candidate);
    if fallback.length_squared() > EPS {
        return Ok(fallback.normalized());
    }
    Err(KeystoneError::invalid("cannot choose an IK bend plane"))
}

/// Rotation that maps a local bone axis onto the given direction.
fn bone_rotation(direction: Vec3) -> Result<Quat> {
    let target = direction.normalized();
    let dot = Vec3::RIGHT.dot(target).clamp(-1.0, 1.0);
    if dot > 1.0 - EPS {
        return Ok(Quat::IDENTITY);
    }
    if dot < -1.0 + EPS {
        let axis = perpendicular(Vec3::RIGHT, Vec3::UP)?;
        return Quat::from_axis_angle(axis, std::f64::consts::PI);
    }
    let axis = Vec3::RIGHT.cross(target).normalized();
    Quat::from_axis_angle(axis, dot.acos())
}

/// Solve a two-bone chain from root toward target in the plane picked by
/// pole. Reach and bend limits clamp the requested target while preserving
/// both bone lengths exactly.
pub fn solve_two_bone(
    chain: BoneChain, root: Vec3, target: Vec3, pole: Vec3, limits: JointLimits,
) -> Result<IkSolution> {
    root.require_finite("IK root")?;
    target.require_finite("IK target")?;
    pole.require_finite("IK pole")?;
    let upper = chain.upper;
    let lower = chain.lower;
    let min_reach = chain.min_reach();
    let max_reach = chain.max_reach();

    let delta = target - root;
    let raw_distance = delta.length();
    let direction = if raw_distance > EPS {
        delta.normalized()
    } else {
        let bias = pole - root;
        if bias.length_squared() > EPS { bias.normalized() } else { Vec3::RIGHT }
    };

    let mut distance = raw_distance.max(min_reach).min(max_reach).max(EPS);
    let reach_clamped = raw_distance > max_reach || raw_distance < min_reach;

    let cosine = ((upper * upper + lower * lower - distance * distance) / (2.0 * upper * lower))
        .clamp(-1.0, 1.0);
    let mut bend = cosine.acos();
    let mut limit_clamped = false;
    if bend < limits.min_bend {
        bend = limits.min_bend;
        limit_clamped = true;
    } else if bend > limits.max_bend {
        bend = limits.max_bend;
        limit_clamped = true;
    }
    if limit_clamped {
        distance = (upper * upper + lower * lower - 2.0 * upper * lower * bend.cos())
            .sqrt()
            .max(min_reach)
            .min(max_reach)
            .max(EPS);
    }

    let along = ((upper * upper - lower * lower + distance * distance) / (2.0 * distance))
        .clamp(0.0, upper);
    let height = (upper * upper - along * along).max(0.0).sqrt();
    let bending_plane = perpendicular(direction, pole - root)?;
    let joint = root + direction * along + bending_plane * height;
    let end = root + direction * distance;
    Ok(IkSolution {
        joint, end, bend, distance, reach_clamped, limit_clamped,
    })
}

/// A named two-bone limb constraint that can rewrite an animation pose.
#[derive(Debug, Clone, PartialEq)]
pub struct LimbIkConstraint {
    pub root: String,
    pub joint: String,
    pub tip: String,
    pub target: Vec3,
    pub pole: Vec3,
    pub chain: BoneChain,
    pub limits: JointLimits,
}

impl LimbIkConstraint {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        root: &str, joint: &str, tip: &str, target: Vec3, pole: Vec3,
        chain: BoneChain, limits: JointLimits,
    ) -> Result<Self> {
        for (label, name) in [("IK root node", root), ("IK joint node", joint), ("IK tip node", tip)] {
            if name.trim().is_empty() {
                return Err(KeystoneError::invalid(format!("{} must be non-blank", label)));
            }
        }
        target.require_finite("IK target")?;
        pole.require_finite("IK pole")?;
        Ok(Self {
            root: root.to_string(), joint: joint.to_string(), tip: tip.to_string(),
            target, pole, chain, limits,
        })
    }

    /// Solve from the current root position and write joint/tip positions
    /// plus bone-space rotations back into the pose.
    pub fn apply(&self, pose: &mut BTreeMap<String, Transform>) -> Result<IkSolution> {
        let root = pose.get(&self.root)
            .ok_or_else(|| KeystoneError::invalid(format!("pose lacks IK root {:?}", self.root)))?
            .position;
        let solution = solve_two_bone(self.chain, root, self.target, self.pole, self.limits)?;
        let upper_rotation = bone_rotation(solution.joint - root)?;
        let lower_rotation = bone_rotation(solution.end - solution.joint)?;
        pose.insert(self.joint.clone(), Transform::with_position(solution.joint)?);
        pose.insert(self.tip.clone(), Transform::with_position(solution.end)?);
        if let Some(transform) = pose.get_mut(&self.root) {
            transform.rotation = upper_rotation;
        }
        if let Some(transform) = pose.get_mut(&self.joint) {
            transform.rotation = lower_rotation;
        }
        Ok(solution)
    }

    pub fn report(&self, solution: &IkSolution) -> Value {
        json!({
            "root": self.root,
            "joint": self.joint,
            "tip": self.tip,
            "target": self.target.as_array(),
            "pole": self.pole.as_array(),
            "solution": solution.report(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bone_chain_reports_reach_envelope() {
        let chain = BoneChain::new(1.0, 0.5).unwrap();
        assert_eq!(chain.min_reach(), 0.5);
        assert_eq!(chain.max_reach(), 1.5);
        assert!(BoneChain::new(0.0, 1.0).is_err());
    }

    #[test]
    fn bone_rotation_maps_local_axis_to_direction() {
        let rotation = bone_rotation(Vec3::UP).unwrap();
        let mapped = rotation.rotate(Vec3::RIGHT).unwrap();
        assert!((mapped - Vec3::UP).length() < 1e-9);
    }
}
