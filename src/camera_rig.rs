//! Camera-attached scene content (port of `keystone.camera_rig`).

use crate::camera::{PerspectiveCamera, MAX_PITCH};
use crate::error::{KeystoneError, Result};
use crate::math3d::{Quat, Vec3};
use crate::scene::{Node, Scene, Transform, OVERLAY_LAYER};

/// A root node that follows one perspective camera, plus camera-space parts.
pub struct CameraRig {
    pub camera: PerspectiveCamera,
    pub root: Node,
    attached: bool,
}

impl CameraRig {
    pub fn new(camera: PerspectiveCamera, name: &str) -> Result<Self> {
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("camera rig name must be a non-blank string"));
        }
        let mut root = Node::new(name);
        root.layer = OVERLAY_LAYER.to_string();
        Ok(Self { camera, root, attached: false })
    }

    pub fn with_defaults(camera: PerspectiveCamera) -> Self {
        Self::new(camera, "camera-rig").expect("default name is valid")
    }

    /// Add the rig root to a scene once.
    pub fn attach_to(&mut self, scene: &mut Scene) -> Result<()> {
        if self.attached { return Ok(()); }
        scene.add(self.root.clone_node())?;
        self.attached = true;
        Ok(())
    }

    /// Attach one part at a camera-space offset.
    pub fn attach(
        &mut self, name: &str, position: Option<Vec3>, rotation: Option<Quat>,
        scale: Option<Vec3>, visible: bool, tags: &[String],
    ) -> Result<()> {
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("camera rig part name must be non-blank"));
        }
        let transform = Transform::new(
            position.unwrap_or(Vec3::ZERO),
            rotation.unwrap_or(Quat::IDENTITY),
            scale.unwrap_or(Vec3::ONE),
        )?;
        let mut node = Node::new(name).with_transform(transform);
        node.visible = visible;
        node.layer = OVERLAY_LAYER.to_string();
        for tag in tags { node.add_tag(tag.clone())?; }
        self.root.add_child(node)?;
        Ok(())
    }

    /// Copy the camera pose onto the rig root.
    pub fn sync(&mut self) -> Result<()> {
        let pitch = self.camera.pitch.clamp(-MAX_PITCH, MAX_PITCH);
        let yaw_only = Quat::from_axis_angle(Vec3::UP, -self.camera.yaw)?;
        let pitch_only = Quat::from_axis_angle(Vec3::RIGHT, pitch)?;
        let rotation = (yaw_only * pitch_only).normalized()?;
        let scale = self.root.transform.scale;
        self.root.transform = Transform::new(self.camera.position, rotation, scale)?;
        Ok(())
    }

    /// The rig root's world matrix in camera space.
    pub fn root_matrix(&self) -> Result<crate::math3d::Mat4> {
        self.root.transform.matrix()
    }
}

impl Node {
    /// Structural clone used when attaching a rig root to a scene.
    fn clone_node(&self) -> Node {
        let mut node = Node::new(&self.name).with_transform(self.transform);
        node.id = self.id.clone();
        node.visible = self.visible;
        node.layer = self.layer.clone();
        node.tags = self.tags.clone();
        for child in &self.children { node.children.push(child.clone_node()); }
        node
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_attaches_parts_and_syncs_pose() {
        let camera = PerspectiveCamera::new(Vec3::new(1.0, 2.0, 3.0), 0.5, 0.1);
        let mut rig = CameraRig::with_defaults(camera);
        assert_eq!(rig.root.layer, OVERLAY_LAYER);
        rig.attach("viewmodel", Some(Vec3::new(0.27, -0.21, -0.6)), None, None, true, &[]).unwrap();
        assert_eq!(rig.root.children.len(), 1);
        rig.sync().unwrap();
        assert_eq!(rig.root.transform.position, rig.camera.position);
        let (f, r, up) = rig.camera.basis();
        assert_eq!(f, rig.camera.forward());
        assert!(r.dot(up).abs() < 1e-9);
        let mut scene = Scene::new("demo");
        rig.attach_to(&mut scene).unwrap();
        assert_eq!(scene.nodes().len(), 3);
    }

    #[test]
    fn validation() {
        let rig = CameraRig::new(PerspectiveCamera::default(), "");
        assert!(rig.is_err());
    }
}
