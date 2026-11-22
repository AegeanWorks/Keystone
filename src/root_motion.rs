//! Root motion extraction and in-place baking (port of `keystone.root_motion`).

use crate::animation::AnimationClip;
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::scene::Transform;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn r(value: f64) -> f64 { (value * 1e6).round() / 1e6 }

/// A root delta between two clip times.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RootMotion {
    pub position: Vec3,
    pub rotation: Quat,
}

impl RootMotion {
    pub fn new(position: Vec3, rotation: Quat) -> Result<Self> {
        position.require_finite("root motion position")?;
        rotation.require_finite("root motion rotation")?;
        Ok(Self { position, rotation: rotation.normalized()? })
    }

    pub fn identity() -> Self { Self { position: Vec3::ZERO, rotation: Quat::IDENTITY } }

    /// Rotation around Y in radians, in the engine's right-handed frame.
    pub fn yaw(&self) -> f64 {
        let q = self.rotation;
        2.0f64.mul_add(q.w * q.y, 2.0 * q.x * q.z)
            .atan2(1.0 - 2.0 * (q.y * q.y + q.z * q.z))
    }

    pub fn to_json(&self) -> Value { root_motion_report(self) }
}

/// Return the root delta between `start` and `end` clip times.
pub fn extract_root_motion(
    clip: &AnimationClip, node_id: &str, start: f64, end: Option<f64>, planar: bool,
) -> Result<RootMotion> {
    if node_id.trim().is_empty() { return Err(KeystoneError::invalid("root motion node id must be non-blank")); }
    if !start.is_finite() || start < 0.0 {
        return Err(KeystoneError::invalid("root motion start must be non-negative"));
    }
    let finish = end.unwrap_or_else(|| clip.duration());
    if !finish.is_finite() || finish < start {
        return Err(KeystoneError::invalid("root motion end must not be before start"));
    }
    let first = clip.sample(start)?;
    let second = clip.sample(finish)?;
    let before = first.get(node_id)
        .ok_or_else(|| KeystoneError::invalid(format!("clip {:?} does not animate {node_id:?}", clip.name)))?;
    let after = second.get(node_id)
        .ok_or_else(|| KeystoneError::invalid(format!("clip {:?} does not animate {node_id:?}", clip.name)))?;
    let mut delta = after.position - before.position;
    if planar { delta = Vec3::new(delta.x, 0.0, delta.z); }
    let rotation = (after.rotation.normalized()? * before.rotation.normalized()?.conjugate()).normalized()?;
    RootMotion::new(delta, rotation)
}

/// Return a copy of `pose` with `node_id` reset to a reference transform.
pub fn in_place_pose(
    pose: &BTreeMap<String, Transform>, node_id: &str, reference: Option<Transform>,
) -> Result<BTreeMap<String, Transform>> {
    if node_id.trim().is_empty() { return Err(KeystoneError::invalid("in-place node id must be non-blank")); }
    if !pose.contains_key(node_id) { return Err(KeystoneError::invalid(format!("pose has no node {node_id:?}"))); }
    let mut result = pose.clone();
    result.insert(node_id.to_string(), reference.unwrap_or_default());
    Ok(result)
}

/// A JSON-safe summary of one root delta.
pub fn root_motion_report(motion: &RootMotion) -> Value {
    json!({
        "schema": 1,
        "position": [r(motion.position.x), r(motion.position.y), r(motion.position.z)],
        "rotation": [r(motion.rotation.w), r(motion.rotation.x), r(motion.rotation.y), r(motion.rotation.z)],
        "yaw": r(motion.yaw()),
    })
}

fn compose(first: RootMotion, second: RootMotion) -> Result<RootMotion> {
    RootMotion::new(first.position + second.position, second.rotation * first.rotation)
}

/// Advance one clip and return its pose and consumed root delta.
pub struct RootMotionPlayer {
    pub clip: AnimationClip,
    pub node_id: String,
    pub speed: f64,
    pub loop_enabled: bool,
    pub planar: bool,
    pub time: f64,
    pub looped: bool,
}

impl RootMotionPlayer {
    pub fn new(
        clip: AnimationClip, node_id: &str, speed: f64, loop_enabled: bool, planar: bool,
    ) -> Result<Self> {
        if node_id.trim().is_empty() { return Err(KeystoneError::invalid("root motion node id must be non-blank")); }
        if !clip.node_ids().contains(&node_id.to_string()) {
            return Err(KeystoneError::invalid(format!("clip {:?} does not animate {node_id:?}", clip.name)));
        }
        if !speed.is_finite() || speed <= 0.0 { return Err(KeystoneError::invalid("root motion player speed must be positive")); }
        if clip.duration() <= 0.0 { return Err(KeystoneError::invalid("root motion player clip must have positive duration")); }
        Ok(Self {
            clip, node_id: node_id.to_string(), speed, loop_enabled, planar,
            time: 0.0, looped: false,
        })
    }

    pub fn duration(&self) -> f64 { self.clip.duration() }
    pub fn done(&self) -> bool { !self.loop_enabled && self.time >= self.duration() - 1e-12 }

    pub fn reset(&mut self) { self.time = 0.0; self.looped = false; }

    pub fn advance(&mut self, dt: f64) -> Result<(BTreeMap<String, Transform>, RootMotion)> {
        if !dt.is_finite() || dt < 0.0 { return Err(KeystoneError::invalid("root motion player dt must be non-negative and finite")); }
        let distance = dt * self.speed;
        if distance / self.duration().max(1e-12) > 1000.0 {
            return Err(KeystoneError::invalid("root motion player dt spans too many loops"));
        }
        self.looped = false;
        let duration = self.duration();
        if !self.loop_enabled {
            let begin = self.time.min(duration);
            let finish = (self.time + distance).min(duration);
            self.time = finish;
            let motion = if finish > begin {
                extract_root_motion(&self.clip, &self.node_id, begin, Some(finish), self.planar)?
            } else { RootMotion::identity() };
            return Ok((self.clip.sample(finish)?, motion));
        }
        let phase = self.time % duration;
        let end_absolute = phase + distance;
        let cycles = (end_absolute / duration) as u64;
        let end = end_absolute - cycles as f64 * duration;
        let motion = if cycles == 0 {
            extract_root_motion(&self.clip, &self.node_id, phase, Some(end), self.planar)?
        } else {
            let mut motion = extract_root_motion(&self.clip, &self.node_id, phase, Some(duration), self.planar)?;
            let cycle = extract_root_motion(&self.clip, &self.node_id, 0.0, Some(duration), self.planar)?;
            for _ in 1..cycles { motion = compose(motion, cycle)?; }
            motion = compose(motion, extract_root_motion(&self.clip, &self.node_id, 0.0, Some(end), self.planar)?)?;
            self.looped = true;
            motion
        };
        self.time += distance;
        Ok((self.clip.sample(end)?, motion))
    }

    pub fn report(&self, motion: &RootMotion) -> Value {
        json!({
            "schema": 1,
            "clip": self.clip.name,
            "node": self.node_id,
            "time": r(if self.loop_enabled { self.time % self.duration() } else { self.time }),
            "looped": self.looped,
            "done": self.done(),
            "motion": root_motion_report(motion),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Track;

    fn clip() -> AnimationClip {
        AnimationClip::new(
            "walk",
            vec![("root".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::new(2.0, 1.0, 0.0)]).unwrap())],
            vec![], vec![], vec![],
        ).unwrap()
    }

    #[test]
    fn extracts_planar_and_3d_deltas() {
        let clip = clip();
        let full = extract_root_motion(&clip, "root", 0.0, None, false).unwrap();
        assert_eq!(full.position, Vec3::new(2.0, 1.0, 0.0));
        let planar = extract_root_motion(&clip, "root", 0.0, None, true).unwrap();
        assert_eq!(planar.position, Vec3::new(2.0, 0.0, 0.0));
        assert!(extract_root_motion(&clip, "missing", 0.0, None, false).is_err());
    }

    #[test]
    fn in_place_pose_resets_root() {
        let clip = clip();
        let pose = clip.sample(1.0).unwrap();
        let baked = in_place_pose(&pose, "root", None).unwrap();
        assert_eq!(baked["root"].position, Vec3::ZERO);
        assert_eq!(pose["root"].position, Vec3::new(2.0, 1.0, 0.0));
    }

    #[test]
    fn player_consumes_loops_and_reports() {
        let mut player = RootMotionPlayer::new(clip(), "root", 1.0, true, true).unwrap();
        let (pose, motion) = player.advance(0.5).unwrap();
        assert_eq!(pose["root"].position, Vec3::new(1.0, 0.5, 0.0));
        assert_eq!(motion.position, Vec3::new(1.0, 0.0, 0.0));
        let (_, looped) = player.advance(0.75).unwrap();
        assert!(player.looped);
        assert_eq!(looped.position, Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(player.report(&motion)["schema"], 1);
        player.reset();
        assert_eq!(player.time, 0.0);
    }
}
