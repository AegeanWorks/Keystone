//! Drive a character body from a root-motion clip.
//! Port of `keystone.root_motion_body`.

use crate::animation::AnimationClip;
use crate::character::{CharacterBody, CharacterController};
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::physics::AABB;
use crate::root_motion::{in_place_pose, root_motion_report, RootMotion, RootMotionPlayer};
use crate::scene::Transform;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A controller body advanced by one clip's root motion.
pub struct RootMotionBody {
    pub player: RootMotionPlayer,
    pub controller: CharacterController,
    pub body: CharacterBody,
    pub rotation: Quat,
    pub last_pose: BTreeMap<String, Transform>,
    pub last_motion: RootMotion,
}

impl RootMotionBody {
    pub fn new(
        clip: AnimationClip, node_id: &str, controller: CharacterController,
        body: CharacterBody, speed: f64, loop_enabled: bool, planar: bool,
    ) -> Result<Self> {
        Ok(Self {
            player: RootMotionPlayer::new(clip, node_id, speed, loop_enabled, planar)?,
            controller, body, rotation: Quat::IDENTITY,
            last_pose: BTreeMap::new(), last_motion: RootMotion::identity(),
        })
    }

    pub fn node_id(&self) -> &str { &self.player.node_id }
    pub fn clip(&self) -> &AnimationClip { &self.player.clip }
    pub fn yaw(&self) -> f64 { RootMotion::new(Vec3::ZERO, self.rotation).unwrap().yaw() }
    pub fn done(&self) -> bool { self.player.done() }

    pub fn reset(&mut self) {
        self.player.reset();
        self.rotation = Quat::IDENTITY;
        self.last_pose.clear();
        self.last_motion = RootMotion::identity();
    }

    /// Advance the clip, move the body and return the in-place pose and delta.
    pub fn step(&mut self, dt: f64, colliders: &[AABB]) -> Result<(BTreeMap<String, Transform>, RootMotion)> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("root motion body dt must be finite and positive"));
        }
        let (pose, motion) = self.player.advance(dt)?;
        let velocity = Vec3::new(motion.position.x / dt, 0.0, motion.position.z / dt);
        self.body = self.controller.step(&self.body, velocity, dt, colliders, None)?;
        self.rotation = (motion.rotation * self.rotation).normalized()?;
        self.last_motion = motion;
        self.last_pose = in_place_pose(&pose, &self.player.node_id, None)?;
        Ok((self.last_pose.clone(), motion))
    }
}

/// A JSON-safe summary of a root-motion body.
pub fn root_motion_body_report(rig: &RootMotionBody) -> Value {
    let r = |value: f64| (value * 1e6).round() / 1e6;
    json!({
        "schema": 1,
        "clip": rig.clip().name,
        "node": rig.node_id(),
        "done": rig.done(),
        "position": [r(rig.body.position.x), r(rig.body.position.y), r(rig.body.position.z)],
        "yaw": r(rig.yaw()),
        "motion": root_motion_report(&rig.last_motion),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Track;

    fn rig() -> RootMotionBody {
        let clip = AnimationClip::new(
            "walk",
            vec![("root".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)]).unwrap())],
            vec![], vec![], vec![],
        ).unwrap();
        RootMotionBody::new(
            clip, "root", CharacterController::default(), CharacterBody::default(),
            1.0, false, true,
        ).unwrap()
    }

    #[test]
    fn step_moves_body_and_resets_root_pose() {
        let mut rig = rig();
        let (pose, motion) = rig.step(0.5, &[]).unwrap();
        assert_eq!(motion.position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(pose["root"].position, Vec3::ZERO);
        assert!(rig.body.position.x > 0.0);
        assert_eq!(root_motion_body_report(&rig)["schema"], 1);
        rig.reset();
        assert_eq!(rig.rotation, Quat::IDENTITY);
        assert!(rig.last_pose.is_empty());
    }
}
