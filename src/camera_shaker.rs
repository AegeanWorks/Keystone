//! Compose deterministic camera shake with a base camera pose.
//! Port of `keystone.camera_shaker`.

use crate::camera::PerspectiveCamera;
use crate::camera_shake::{shake_report, CameraShake};
use crate::error::Result;
use serde_json::{json, Value};

/// Apply a `CameraShake` offset on top of an immutable base camera pose.
pub struct CameraShaker {
    pub camera: PerspectiveCamera,
    pub shake: CameraShake,
    pub local: bool,
}

impl CameraShaker {
    pub fn new(camera: PerspectiveCamera, shake: CameraShake, local: bool) -> Self {
        Self { camera, shake, local }
    }

    pub fn add(&mut self, amount: f64) -> Result<()> { self.shake.add(amount) }
    pub fn update(&mut self, dt: f64) -> Result<()> { self.shake.update(dt) }

    /// Return the composed camera; the base camera is never changed.
    pub fn pose(&self) -> PerspectiveCamera {
        let offset = self.shake.sample();
        let position = if self.local {
            self.camera.position + self.camera.right() * offset.position.x
                + self.camera.up() * offset.position.y
                + self.camera.forward() * offset.position.z
        } else {
            self.camera.position + offset.position
        };
        PerspectiveCamera {
            position,
            yaw: self.camera.yaw + offset.yaw,
            pitch: self.camera.pitch + offset.pitch,
            fov_y: self.camera.fov_y,
            near: self.camera.near,
            far: self.camera.far,
        }
    }
}

/// A JSON-safe summary of a base pose and its shaken pose.
pub fn camera_shaker_report(shaker: &CameraShaker) -> Value {
    let r = |value: f64| (value * 1e6).round() / 1e6;
    let base = &shaker.camera;
    let pose = shaker.pose();
    json!({
        "schema": 1,
        "local": shaker.local,
        "base": {
            "position": [r(base.position.x), r(base.position.y), r(base.position.z)],
            "yaw": r(base.yaw), "pitch": r(base.pitch),
        },
        "pose": {
            "position": [r(pose.position.x), r(pose.position.y), r(pose.position.z)],
            "yaw": r(pose.yaw), "pitch": r(pose.pitch),
        },
        "shake": shake_report(&shaker.shake),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Vec3;

    #[test]
    fn world_and_local_offsets() {
        let camera = PerspectiveCamera::new(Vec3::new(1.0, 2.0, 3.0), 0.0, 0.0);
        let mut shake = CameraShake::with_defaults(9);
        shake.add(0.5).unwrap();
        shake.update(0.1).unwrap();
        let world = CameraShaker::new(camera.clone(), shake.clone(), false);
        let local = CameraShaker::new(camera.clone(), shake, true);
        assert_ne!(world.pose().position, local.pose().position);
        assert_eq!(camera.position, Vec3::new(1.0, 2.0, 3.0));
        let report = camera_shaker_report(&world);
        assert_eq!(report["schema"], 1);
        assert_eq!(report["base"]["yaw"], 0.0);
    }
}
