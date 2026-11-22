//! Small software rasterizer used by the headless renderer.
//!
//! It consumes the same `MeshData`, `Transform` and `Camera` types as the
//! (future) GPU renderer and writes RGB pixels through `png.rs`.

use crate::error::Result;
use crate::geometry::MeshData;
use crate::math3d::Vec3;
use crate::scene::{Camera, Transform};
use std::path::Path;

/// An RGB framebuffer with a per-pixel depth buffer.
#[derive(Clone)]
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    color: Vec<u8>,
    depth: Vec<f64>,
}

impl Framebuffer {
    pub fn new(width: usize, height: usize) -> Self {
        assert!(width > 0 && height > 0, "framebuffer dimensions must be positive");
        Self {
            width, height,
            color: vec![0u8; width * height * 3],
            depth: vec![f64::INFINITY; width * height],
        }
    }

    pub fn clear(&mut self, color: [u8; 3]) {
        for pixel in self.color.chunks_exact_mut(3) {
            pixel.copy_from_slice(&color);
        }
        self.depth.fill(f64::INFINITY);
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let index = (y * self.width + x) * 3;
        [self.color[index], self.color[index + 1], self.color[index + 2]]
    }

    fn put(&mut self, x: usize, y: usize, z: f64, color: [u8; 3]) {
        let index = y * self.width + x;
        if z < self.depth[index] {
            self.depth[index] = z;
            let offset = index * 3;
            self.color[offset..offset + 3].copy_from_slice(&color);
        }
    }

    /// Write a pixel directly, ignoring depth (used for screen-space UI).
    pub fn set_pixel(&mut self, x: usize, y: usize, color: [u8; 3]) {
        if x < self.width && y < self.height {
            let index = (y * self.width + x) * 3;
            self.color[index..index + 3].copy_from_slice(&color);
        }
    }

    pub fn as_rgb(&self) -> &[u8] { &self.color }
    pub fn color_mut(&mut self) -> &mut [u8] { &mut self.color }

    pub fn encode_png(&self) -> Result<Vec<u8>> {
        crate::png::encode_rgb8(self.width as u32, self.height as u32, &self.color)
    }

    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<()> {
        crate::png::save_rgb8(path, self.width as u32, self.height as u32, &self.color)
    }

    /// Rasterize one triangle whose vertices are already in NDC space.
    pub fn rasterize_ndc(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [u8; 3]) {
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
                let z = (a.z * w0 + b.z * w1 + c.z * w2) / total;
                self.put(x, y, z, color);
            }
        }
    }
}

/// Render a shaded mesh into a framebuffer using the camera's view/projection.
pub fn render_mesh(
    framebuffer: &mut Framebuffer, mesh: &MeshData, transform: &Transform,
    camera: &Camera, base_color: [u8; 3],
) -> Result<()> {
    let view_projection = camera.projection()? * camera.view()?;
    render_mesh_matrix(framebuffer, mesh, &transform.matrix()?, &view_projection, base_color)
}

/// Lighting inputs for software shading, derived from the authored scene.
#[derive(Debug, Clone)]
pub struct Lighting {
    pub direction: Vec3,
    pub intensity: f64,
    pub ambient: Vec3,
    pub point_lights: Vec<(Vec3, Vec3, f64, f64)>,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            direction: Vec3::new(0.4, 0.8, 0.6).normalized(),
            intensity: 1.0,
            ambient: Vec3::new(0.25, 0.25, 0.25),
            point_lights: Vec::new(),
        }
    }
}

/// Render a mesh with an explicit world matrix and view-projection.
///
/// Scene capture uses this because a node's world matrix comes from the
/// hierarchy rather than one local `Transform`. Sharing the shading path keeps
/// the headless trace hash and captured pixels from drifting apart.
pub fn render_mesh_matrix(
    framebuffer: &mut Framebuffer, mesh: &MeshData,
    model: &crate::math3d::Mat4, view_projection: &crate::math3d::Mat4,
    base_color: [u8; 3],
) -> Result<()> {
    render_mesh_lit(framebuffer, mesh, model, view_projection, base_color, &Lighting::default())
}

/// Render a mesh with scene-derived lighting (directional, ambient, point).
pub fn render_mesh_lit(
    framebuffer: &mut Framebuffer, mesh: &MeshData,
    model: &crate::math3d::Mat4, view_projection: &crate::math3d::Mat4,
    base_color: [u8; 3], lighting: &Lighting,
) -> Result<()> {
    let light = lighting.direction.normalized();
    for triangle in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (triangle[0], triangle[1], triangle[2]);
        let p = [
            view_projection.project_point(model.transform_point(mesh.positions[i0])?)?,
            view_projection.project_point(model.transform_point(mesh.positions[i1])?)?,
            view_projection.project_point(model.transform_point(mesh.positions[i2])?)?,
        ];
        let normal = (mesh.positions[i1] - mesh.positions[i0])
            .cross(mesh.positions[i2] - mesh.positions[i0]).normalized();
        let mut shade = lighting.ambient.x * 0.3 + lighting.intensity * normal.dot(light).max(0.0);
        let center = model.transform_point((mesh.positions[i0] + mesh.positions[i1] + mesh.positions[i2]) * (1.0 / 3.0))?;
        for (position, _color, intensity, radius) in &lighting.point_lights {
            let delta = *position - center;
            let distance = delta.length();
            if distance < *radius && distance > 1e-9 {
                let falloff = (1.0 - distance / radius) * intensity
                    * (-delta / distance).dot(normal).max(0.0);
                shade += falloff;
            }
        }
        let color = [
            (base_color[0] as f64 * shade).round().clamp(0.0, 255.0) as u8,
            (base_color[1] as f64 * shade).round().clamp(0.0, 255.0) as u8,
            (base_color[2] as f64 * shade).round().clamp(0.0, 255.0) as u8,
        ];
        framebuffer.rasterize_ndc(p[0], p[1], p[2], color);
    }
    Ok(())
}

/// Add a bright-pass bloom: pixels above `threshold` bleed into neighbours.
///
/// Deterministic and in-place; the threshold and blur weight are fixed math,
/// so replay hashes stay stable.
pub fn apply_bloom(framebuffer: &mut Framebuffer, threshold: f64, weight: f64) {
    if !threshold.is_finite() || threshold <= 0.0 || weight <= 0.0 { return; }
    let width = framebuffer.width;
    let height = framebuffer.height;
    let original = framebuffer.color.clone();
    let lum = |pixel: &[u8]| -> f64 {
        (pixel[0] as f64 * 0.2126 + pixel[1] as f64 * 0.7152 + pixel[2] as f64 * 0.0722) / 255.0
    };
    for y in 0..height {
        for x in 0..width {
            let index = (y * width + x) * 3;
            let mut spread = [0.0, 0.0, 0.0];
            let mut samples = 0.0;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    // A bright neighbour bleeds into this pixel. Skipping the
                    // threshold test on the centre is what creates the halo.
                    let sx = x as isize + dx;
                    let sy = y as isize + dy;
                    if sx < 0 || sy < 0 || sx >= width as isize || sy >= height as isize { continue; }
                    let source = (sy as usize * width + sx as usize) * 3;
                    let contribution = (lum(&original[source..source + 3]) - threshold).max(0.0);
                    for channel in 0..3 { spread[channel] += original[source + channel] as f64 * contribution; }
                    samples += contribution;
                }
            }
            if samples > 0.0 {
                for channel in 0..3 {
                    let addition = spread[channel] / samples * weight;
                    framebuffer.color[index + channel] =
                        (original[index + channel] as f64 + addition).clamp(0.0, 255.0).round() as u8;
                }
            }
        }
    }
}

/// Apply deterministic post-processing (exposure, tone map, vignette) in place.
pub fn apply_post(framebuffer: &mut Framebuffer, post: &crate::scene::PostSettings) {
    if !post.enabled { return; }
    for y in 0..framebuffer.height {
        for x in 0..framebuffer.width {
            let index = (y * framebuffer.width + x) * 3;
            let mut rgb = [0.0, 0.0, 0.0];
            for channel in 0..3 {
                let linear = framebuffer.color[index + channel] as f64 / 255.0 * post.exposure;
                rgb[channel] = match post.tone.as_str() {
                    "reinhard" => linear / (1.0 + linear),
                    "aces" => ((linear * (2.51 * linear + 0.03))
                        / (linear * (2.43 * linear + 0.59) + 0.14)).clamp(0.0, 1.0),
                    _ => linear,
                };
            }
            if post.vignette > 0.0 {
                let dx = (x as f64 / framebuffer.width as f64 - 0.5) * 2.0;
                let dy = (y as f64 / framebuffer.height as f64 - 0.5) * 2.0;
                let falloff = 1.0 - post.vignette * (dx * dx + dy * dy).min(1.0);
                for channel in 0..3 { rgb[channel] *= falloff; }
            }
            for channel in 0..3 {
                framebuffer.color[index + channel] = (rgb[channel].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    #[test]
    fn rasterizes_a_triangle_with_depth() {
        let mut fb = Framebuffer::new(16, 16);
        fb.clear([0, 0, 0]);
        fb.rasterize_ndc(
            Vec3::new(-1.0, -1.0, 0.2), Vec3::new(1.0, -1.0, 0.2), Vec3::new(0.0, 1.0, 0.2),
            [255, 255, 255],
        );
        let center = fb.pixel(8, 8);
        assert_eq!(center, [255, 255, 255]);
        assert_eq!(fb.pixel(0, 0), [0, 0, 0]);
    }

    #[test]
    fn renders_cube_to_png_bytes() {
        let mut fb = Framebuffer::new(64, 64);
        fb.clear([12, 20, 30]);
        render_mesh(&mut fb, &primitives::cube_default(), &Transform::default(), &Camera::default(), [240, 200, 80]).unwrap();
        let png = fb.encode_png().unwrap();
        assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        // The cube must cover the centre; corners stay at the clear colour.
        assert_ne!(fb.pixel(32, 32), [12, 20, 30]);
        assert_eq!(fb.pixel(0, 0), [12, 20, 30]);
    }
}
