//! Present a root-motion body on scene nodes.
//! Port of `keystone.root_motion_presenter`.

use crate::animation::apply_pose;
use crate::error::Result;
use crate::physics::AABB;
use crate::root_motion::{root_motion_report, RootMotion};
use crate::root_motion_body::{root_motion_body_report, RootMotionBody};
use crate::scene::{Node, Scene, Transform};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Sync one scene container to a root-motion body and apply its pose.
pub struct RootMotionPresenter {
    pub rig: RootMotionBody,
    pub container: Node,
    pub last_updated: Vec<String>,
}

impl RootMotionPresenter {
    pub fn new(rig: RootMotionBody, container: Node) -> Self {
        let mut presenter = Self { rig, container, last_updated: Vec::new() };
        presenter.sync();
        presenter
    }

    /// Place the container at the body position and yaw, keeping its scale.
    pub fn sync(&mut self) -> &Node {
        let scale = self.container.transform.scale;
        self.container.transform = Transform::new(
            self.rig.body.position, self.rig.rotation, scale,
        ).unwrap_or_default();
        &self.container
    }

    /// Advance the rig, sync the container and apply the in-place pose.
    pub fn step(
        &mut self, scene: &mut Scene, dt: f64, colliders: &[AABB],
    ) -> Result<(BTreeMap<String, Transform>, RootMotion)> {
        let (pose, motion) = self.rig.step(dt, colliders)?;
        self.sync();
        // The container may be owned by `scene`; find it by id/name there.
        let key = if self.container.id.is_empty() { self.container.name.clone() } else { self.container.id.clone() };
        self.last_updated = apply_pose(scene, &pose, None)?;
        if !self.last_updated.contains(&key) { self.last_updated.push(key); }
        self.last_updated.sort();
        Ok((pose, motion))
    }
}

/// A JSON-safe summary of a presenter's last step.
pub fn root_motion_presenter_report(presenter: &RootMotionPresenter) -> Value {
    let r = |value: f64| (value * 1e6).round() / 1e6;
    let body = root_motion_body_report(&presenter.rig);
    json!({
        "schema": 1,
        "container": if presenter.container.id.is_empty() { presenter.container.name.clone() } else { presenter.container.id.clone() },
        "position": body["position"],
        "yaw": r(presenter.rig.yaw()),
        "updated": presenter.last_updated,
        "motion": root_motion_report(&presenter.rig.last_motion),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{AnimationClip, Track};
    use crate::character::{CharacterBody, CharacterController};
    use crate::math3d::Vec3;
    use crate::scene::Node;

    #[test]
    fn presenter_syncs_container_and_applies_pose() {
        let clip = AnimationClip::new(
            "walk",
            vec![
                ("root".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0)]).unwrap()),
                ("head".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.5, 0.0)]).unwrap()),
            ],
            vec![], vec![], vec![],
        ).unwrap();
        let rig = RootMotionBody::new(
            clip, "root", CharacterController::default(), CharacterBody::default(),
            1.0, false, true,
        ).unwrap();
        let container = Node::new("actor").with_id("actor").unwrap();
        let mut presenter = RootMotionPresenter::new(rig, container);
        let mut scene = Scene::new("demo");
        scene.add(Node::new("head").with_id("head").unwrap()).unwrap();
        presenter.step(&mut scene, 0.5, &[]).unwrap();
        assert!(presenter.last_updated.contains(&"head".to_string()));
        assert!(presenter.container.transform.position.x > 0.0);
        assert_eq!(root_motion_presenter_report(&presenter)["container"], "actor");
    }
}
