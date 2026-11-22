//! Deterministic CPU shadow mapping for the headless renderer.
//!
//! A depth map is rasterized from the directional light, then a ground-plane
//! receiver samples it in screen space. All math is f64 and iteration order is
//! fixed, so enabling shadows changes pixels but never replay hashes.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Mat4, Vec3};
use crate::render::Framebuffer;
use crate::scene::{DirectionalLight, Node};

/// Light-space depth map.
#[derive(Debug, Clone)]
pub struct ShadowMap {
    width: usize,
    height: usize,
    depth: Vec<f64>,
    view_proj: Mat4,
    bias: f64,
}

impl ShadowMap {
    /// Rasterize scene geometry from the light's point of view.
    pub fn build(nodes: &[&Node], light: DirectionalLight, extent: f64) -> Result<Self> {
        if !extent.is_finite() || extent <= 0.0 {
            return Err(KeystoneError::invalid("shadow extent must be finite and positive"));
        }
        let width = 128usize;
        let height = 128usize;
        let direction = light.direction.normalized();
        let eye = direction * -extent;
        let view = Mat4::look_at(eye, Vec3::ZERO, Vec3::UP)?;
        let projection = Mat4::orthographic(-extent, extent, -extent, extent, 0.1, extent * 4.0)?;
        let view_proj = projection * view;
        let mut map = Self {
            width, height, depth: vec![f64::INFINITY; width * height],
            view_proj, bias: 1e-3,
        };
        for node in nodes {
            if !node.visible { continue; }
            let Some(mesh) = &node.mesh else { continue; };
            let world = node.world_matrix(Mat4::identity())?;
            for triangle in mesh.indices.chunks_exact(3) {
                let points = [
                    view_proj.project_point(world.transform_point(mesh.positions[triangle[0]])?)?,
                    view_proj.project_point(world.transform_point(mesh.positions[triangle[1]])?)?,
                    view_proj.project_point(world.transform_point(mesh.positions[triangle[2]])?)?,
                ];
                map.rasterize_depth(points[0], points[1], points[2]);
            }
        }
        Ok(map)
    }

    fn rasterize_depth(&mut self, a: Vec3, b: Vec3, c: Vec3) {
        let to_screen = |v: Vec3| -> Vec3 {
            Vec3::new(
                (v.x + 1.0) * 0.5 * self.width as f64,
                (1.0 - v.y) * 0.5 * self.height as f64,
                v.z,
            )
        };
        let (a, b, c) = (to_screen(a), to_screen(b), to_screen(c));
        let edge = |p: Vec3, q: Vec3, r: Vec3| -> f64 {
            (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)
        };
        let area = edge(a, b, c);
        if area.abs() < 1e-9 { return; }
        let min_x = a.x.min(b.x).min(c.x).max(0.0).floor() as usize;
        let max_x = a.x.max(b.x).max(c.x).min(self.width as f64 - 1.0).ceil() as usize;
        let min_y = a.y.min(b.y).min(c.y).max(0.0).floor() as usize;
        let max_y = a.y.max(b.y).max(c.y).min(self.height as f64 - 1.0).ceil() as usize;
        let sign = if area > 0.0 { 1.0 } else { -1.0 };
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let point = Vec3::new(x as f64 + 0.5, y as f64 + 0.5, 0.0);
                let w0 = edge(a, b, point) * sign;
                let w1 = edge(b, c, point) * sign;
                let w2 = edge(c, a, point) * sign;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                let total = w0 + w1 + w2;
                if total.abs() < 1e-12 { continue; }
                let depth = (a.z * w0 + b.z * w1 + c.z * w2) / total;
                let index = y * self.width + x;
                if depth < self.depth[index] { self.depth[index] = depth; }
            }
        }
    }

    /// True when the world point is occluded from the light.
    pub fn occluded(&self, point: Vec3) -> bool {
        let Ok(ndc) = self.view_proj.project_point(point) else { return false; };
        if ndc.x < -1.0 || ndc.x > 1.0 || ndc.y < -1.0 || ndc.y > 1.0 || ndc.z < -1.0 || ndc.z > 1.0 {
            return false;
        }
        let x = ((ndc.x + 1.0) * 0.5 * self.width as f64)
            .clamp(0.0, self.width as f64 - 1.0) as usize;
        let y = ((1.0 - ndc.y) * 0.5 * self.height as f64)
            .clamp(0.0, self.height as f64 - 1.0) as usize;
        let stored = self.depth[y * self.width + x];
        stored.is_finite() && ndc.z > stored + self.bias
    }

    /// Darken ground-plane receivers that fall in shadow.
    ///
    /// Rays are derived analytically from the camera basis rather than by
    /// inverting a projective matrix (`Mat4::inverse` is affine-only).
    pub fn apply_to_frame(
        &self, frame: &mut Framebuffer, camera: &crate::scene::Camera, ground_y: f64,
    ) -> Result<()> {
        let forward = (camera.target - camera.position).normalized();
        if forward.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("shadow camera needs a valid direction"));
        }
        let right = forward.cross(camera.up).normalized();
        let up = right.cross(forward);
        let tan = (camera.fov_y_degrees.to_radians() * 0.5).tan();
        let aspect = camera.aspect;
        for y in 0..frame.height {
            for x in 0..frame.width {
                let ndc_x = (x as f64 + 0.5) / frame.width as f64 * 2.0 - 1.0;
                let ndc_y = 1.0 - (y as f64 + 0.5) / frame.height as f64 * 2.0;
                let direction = (forward
                    + right * (ndc_x * aspect * tan)
                    + up * (ndc_y * tan)).normalized();
                if direction.y.abs() < 1e-9 { continue; }
                let t = (ground_y - camera.position.y) / direction.y;
                if t <= 0.0 { continue; }
                let world = camera.position + direction * t;
                if !self.occluded(world) { continue; }
                let index = (y * frame.width + x) * 3;
                for channel in 0..3 {
                    let value = frame.as_rgb()[index + channel];
                    frame.color_mut()[index + channel] = (value as f64 * 0.45).round() as u8;
                }
            }
        }
        Ok(())
    }

    pub fn report(&self) -> serde_json::Value {
        let written = self.depth.iter().filter(|value| value.is_finite()).count();
        serde_json::json!({
            "schema": 1, "width": self.width, "height": self.height,
            "written_depth_samples": written, "bias": self.bias,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Transform;

    fn scene_with_cube() -> Vec<Node> {
        let mut cube = Node::new("cube").with_id("cube-1").unwrap()
            .with_transform(Transform::with_position(Vec3::ZERO).unwrap());
        cube.mesh = Some(crate::primitives::cube_default());
        vec![cube]
    }

    #[test]
    fn shadow_map_rasterizes_geometry() {
        let nodes = scene_with_cube();
        let refs: Vec<&Node> = nodes.iter().collect();
        let map = ShadowMap::build(&refs, DirectionalLight::default(), 10.0).unwrap();
        assert!(map.report()["written_depth_samples"].as_u64().unwrap() > 0,
                "the light view must contain rasterized depth");
    }

    #[test]
    fn shadows_change_receiver_pixels() {
        let nodes = scene_with_cube();
        let refs: Vec<&Node> = nodes.iter().collect();
        let map = ShadowMap::build(&refs, DirectionalLight::default(), 10.0).unwrap();

        let mut frame = Framebuffer::new(32, 32);
        frame.clear([200, 200, 200]);
        let camera = crate::scene::Camera::default();
        map.apply_to_frame(&mut frame, &camera, -1.0).unwrap();
        let original = [200u8, 200, 200];
        assert!(frame.as_rgb().chunks_exact(3).any(|pixel| pixel != original),
                "a receiver under the cube must be darkened");
    }

    #[test]
    fn shadow_build_rejects_bad_extent() {
        assert!(ShadowMap::build(&[], DirectionalLight::default(), 0.0).is_err());
    }
}
