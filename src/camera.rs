//! Perspective camera with yaw/pitch orientation and fly-style movement.
//! Port of `keystone.camera`.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Mat4, Vec3};
use std::f64::consts::TAU;

pub const MAX_PITCH: f64 = 89.0_f64.to_radians();

#[derive(Debug, Clone, PartialEq)]
pub struct PerspectiveCamera {
    pub position: Vec3,
    pub yaw: f64,
    pub pitch: f64,
    pub fov_y: f64,
    pub near: f64,
    pub far: f64,
}

impl Default for PerspectiveCamera {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO, yaw: 0.0, pitch: 0.0,
            fov_y: 60.0, near: 0.1, far: 1000.0,
        }
    }
}

impl PerspectiveCamera {
    pub fn new(position: Vec3, yaw: f64, pitch: f64) -> Self {
        Self {
            position,
            yaw,
            pitch: pitch.clamp(-MAX_PITCH, MAX_PITCH),
            ..Self::default()
        }
    }

    pub fn forward(&self) -> Vec3 {
        let pitch = self.pitch.clamp(-MAX_PITCH, MAX_PITCH);
        let cos_pitch = pitch.cos();
        Vec3::new(
            self.yaw.sin() * cos_pitch,
            pitch.sin(),
            -self.yaw.cos() * cos_pitch,
        )
    }

    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::UP).normalized()
    }

    /// Camera-local up, tilted with pitch (unlike world `Vec3::UP`).
    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward()).normalized()
    }

    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = self.forward();
        let right = forward.cross(Vec3::UP).normalized();
        (forward, right, right.cross(forward).normalized())
    }

    pub fn view_matrix(&self) -> Result<Mat4> {
        Mat4::look_at(self.position, self.position + self.forward(), Vec3::UP)
    }

    pub fn projection_matrix(&self, aspect: f64) -> Result<Mat4> {
        Mat4::perspective(self.fov_y, aspect, self.near, self.far)
    }

    pub fn view_projection(&self, aspect: f64) -> Result<Mat4> {
        Ok(self.projection_matrix(aspect)? * self.view_matrix()?)
    }

    pub fn move_by(&mut self, forward: f64, right: f64, up: f64) {
        self.position = self.position + self.forward() * forward
            + self.right() * right + Vec3::UP * up;
    }

    pub fn rotate(&mut self, yaw_delta: f64, pitch_delta: f64) {
        self.yaw = (self.yaw + yaw_delta).rem_euclid(TAU);
        self.pitch = (self.pitch + pitch_delta).clamp(-MAX_PITCH, MAX_PITCH);
    }

    pub fn look_at(&mut self, target: Vec3) -> Result<()> {
        let direction = (target - self.position).normalized();
        if direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("camera cannot look at its own position"));
        }
        self.yaw = direction.x.atan2(-direction.z);
        self.pitch = direction.y.clamp(-1.0, 1.0).asin().clamp(-MAX_PITCH, MAX_PITCH);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_right_up_form_a_basis() {
        let camera = PerspectiveCamera::new(Vec3::ZERO, 0.0, 0.0);
        assert_eq!(camera.forward(), Vec3::FORWARD);
        assert_eq!(camera.right(), Vec3::RIGHT);
        assert_eq!(camera.up(), Vec3::UP);
        let (f, r, u) = camera.basis();
        assert_eq!((f, r, u), (Vec3::FORWARD, Vec3::RIGHT, Vec3::UP));

        let yawed = PerspectiveCamera::new(Vec3::ZERO, std::f64::consts::FRAC_PI_2, 0.0);
        assert!((yawed.forward().x - 1.0).abs() < 1e-9);
        assert!((yawed.forward().z).abs() < 1e-9);
    }

    #[test]
    fn pitch_is_clamped() {
        let mut camera = PerspectiveCamera::default();
        camera.rotate(0.0, 10.0);
        assert!((camera.pitch - MAX_PITCH).abs() < 1e-12);
        camera.rotate(0.0, -10.0);
        assert!((camera.pitch + MAX_PITCH).abs() < 1e-12);
    }

    #[test]
    fn look_at_and_movement() {
        let mut camera = PerspectiveCamera::default();
        camera.look_at(Vec3::new(1.0, 0.0, -1.0)).unwrap();
        assert!((camera.yaw - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
        camera.move_by(1.0, 0.0, 0.0);
        assert!(camera.position.length() > 0.5);
        assert!(camera.look_at(camera.position).is_err());
        assert!(camera.view_projection(1.5).is_ok());
    }
}
