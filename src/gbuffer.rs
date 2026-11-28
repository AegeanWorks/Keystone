//! Deterministic G-buffer: albedo, world normal and depth targets, with a
//! separate deferred lighting pass. The default build uses a single combined
//! rasterizer; the wgpu tier fills the same logical targets with MRT.

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::math3d::{Mat4, Vec3};
use crate::render::Framebuffer;
use crate::rng::sha256;
use crate::scene::DirectionalLight;
use serde_json::{json, Value};

/// One resolved G-buffer texel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GBufferSample {
    pub albedo: [u8; 3],
    pub normal: Vec3,
    pub depth: f64,
}

/// Three parallel buffers indexed top-down by row-major position.
#[derive(Debug, Clone, PartialEq)]
pub struct GBuffer {
    pub width: usize,
    pub height: usize,
    pub albedo: Vec<[u8; 3]>,
    pub normal: Vec<Vec3>,
    pub depth: Vec<f64>,
}

impl GBuffer {
    pub fn new(width: usize, height: usize) -> Self {
        assert!(width > 0 && height > 0, "G-buffer dimensions must be positive");
        let count = width * height;
        Self {
            width, height,
            albedo: vec![[0, 0, 0]; count],
            normal: vec![Vec3::ZERO; count],
            depth: vec![f64::INFINITY; count],
        }
    }

    /// Depth-tested texel write. Closer surfaces replace the old sample.
    pub fn write(
        &mut self, x: usize, y: usize, albedo: [u8; 3], normal: Vec3, depth: f64,
    ) -> bool {
        if x >= self.width || y >= self.height || !depth.is_finite() { return false; }
        let index = y * self.width + x;
        if depth >= self.depth[index] { return false; }
        self.albedo[index] = albedo;
        self.normal[index] = normal;
        self.depth[index] = depth;
        true
    }

    pub fn at(&self, x: usize, y: usize) -> Option<GBufferSample> {
        if x >= self.width || y >= self.height { return None; }
        let index = y * self.width + x;
        Some(GBufferSample {
            albedo: self.albedo[index], normal: self.normal[index], depth: self.depth[index],
        })
    }

    pub fn report(&self) -> Value {
        let mut albedo_bytes = Vec::with_capacity(self.albedo.len() * 3);
        for pixel in &self.albedo { albedo_bytes.extend_from_slice(pixel); }
        let mut normal_bytes = Vec::with_capacity(self.normal.len() * 12);
        for normal in &self.normal { normal_bytes.extend_from_slice(&normal.x.to_be_bytes()); }
        json!({
            "width": self.width, "height": self.height,
            "written": self.depth.iter().filter(|d| d.is_finite()).count(),
            "albedo_sha256": sha256(&albedo_bytes).iter().map(|b| format!("{b:02x}")
                ).collect::<String>(),
            "normal_x_sha256": sha256(&normal_bytes).iter().map(|b| format!("{b:02x}")
                ).collect::<String>(),
        })
    }
}

fn edge(a: (f64, f64), b: (f64, f64), point: (f64, f64)) -> f64 {
    (b.0 - a.0) * (point.1 - a.1) - (b.1 - a.1) * (point.0 - a.0)
}

/// Rasterize one mesh into albedo, normal and depth targets. World normals
/// come from the mesh linear transform; depth is NDC z from the mvp matrix.
pub fn rasterize_mesh(
    buffer: &mut GBuffer, mesh: &MeshData, world: Mat4, mvp: Mat4, albedo: [u8; 3],
) -> Result<usize> {
    if mesh.indices.len() % 3 != 0 { return Err(KeystoneError::invalid("mesh indices must be triangles")); }
    let mut written = 0usize;
    for triangle in mesh.indices.chunks_exact(3) {
        let mut projected = Vec::with_capacity(3);
        let mut world_normals = Vec::with_capacity(3);
        for &index in triangle {
            let position = *mesh.positions.get(index)
                .ok_or_else(|| KeystoneError::invalid("mesh index out of range"))?;
            let ndc = mvp.project_point(world.transform_point(position)?)?;
            let px = (ndc.x + 1.0) * 0.5 * buffer.width as f64;
            let py = (1.0 - ndc.y) * 0.5 * buffer.height as f64;
            projected.push((px, py, ndc.z));
            let normal = mesh.normals.get(index).copied().unwrap_or(Vec3::FORWARD);
            world_normals.push(world.transform_direction(normal).normalized());
        }
        let [a, b, c] = [projected[0], projected[1], projected[2]];
        let area = edge((a.0, a.1), (b.0, b.1), (c.0, c.1));
        if area.abs() < 1e-12 { continue; }
        let min_x = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
        let max_x = a.0.max(b.0).max(c.0).ceil().min(buffer.width as f64 - 1.0) as usize;
        let min_y = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
        let max_y = a.1.max(b.1).max(c.1).ceil().min(buffer.height as f64 - 1.0) as usize;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let point = (x as f64 + 0.5, y as f64 + 0.5);
                let wa = edge((b.0, b.1), (c.0, c.1), point) / area;
                let wb = edge((c.0, c.1), (a.0, a.1), point) / area;
                let wc = edge((a.0, a.1), (b.0, b.1), point) / area;
                if wa < 0.0 || wb < 0.0 || wc < 0.0 { continue; }
                let depth = wa * a.2 + wb * b.2 + wc * c.2;
                let normal = Vec3::new(
                    wa * world_normals[0].x + wb * world_normals[1].x + wc * world_normals[2].x,
                    wa * world_normals[0].y + wb * world_normals[1].y + wc * world_normals[2].y,
                    wa * world_normals[0].z + wb * world_normals[1].z + wc * world_normals[2].z,
                ).normalized();
                if buffer.write(x, y, albedo, normal, depth) { written += 1; }
            }
        }
    }
    Ok(written)
}

/// Shade every covered G-buffer texel with ambient plus directional lights.
pub fn deferred_lighting(
    buffer: &GBuffer, lights: &[DirectionalLight], ambient: Vec3,
) -> Result<Framebuffer> {
    deferred_lighting_gi(buffer, lights, ambient, &|_x, _y| Vec3::ZERO)
}

/// Deferred shading with an additional indirect term per screen pixel.
pub fn deferred_lighting_gi(
    buffer: &GBuffer, lights: &[DirectionalLight], ambient: Vec3,
    gi: &dyn Fn(usize, usize) -> Vec3,
) -> Result<Framebuffer> {
    ambient.require_finite("deferred ambient")?;
    let mut frame = Framebuffer::new(buffer.width, buffer.height);
    frame.clear([0, 0, 0]);
    for light in lights {
        light.direction.require_finite("deferred light direction")?;
    }
    for y in 0..buffer.height {
        for x in 0..buffer.width {
            let Some(sample) = buffer.at(x, y).filter(|s| s.depth.is_finite()) else { continue; };
            let indirect = gi(x, y);
            let mut rgb = [
                ambient.x + indirect.x, ambient.y + indirect.y, ambient.z + indirect.z,
            ];
            for light in lights {
                let ndl = sample.normal.dot(-light.direction.normalized()).max(0.0);
                let contribution = ndl * light.intensity;
                rgb[0] += light.color.x * contribution;
                rgb[1] += light.color.y * contribution;
                rgb[2] += light.color.z * contribution;
            }
            let shaded = [
                (sample.albedo[0] as f64 * rgb[0]).round().clamp(0.0, 255.0) as u8,
                (sample.albedo[1] as f64 * rgb[1]).round().clamp(0.0, 255.0) as u8,
                (sample.albedo[2] as f64 * rgb[2]).round().clamp(0.0, 255.0) as u8,
            ];
            frame.set_pixel(x, y, shaded);
            frame.set_depth(x, y, sample.depth);
        }
    }
    Ok(frame)
}

/// Composite weighted-blended transparent fragments over a shaded frame.
pub fn composite_transparent_oit(
    frame: &mut Framebuffer, fragments: &[crate::transparent_oit::OitFragment],
    config: &crate::transparent_oit::OitConfig,
) -> Result<usize> {
    crate::transparent_oit::composite_transparent(frame, fragments, config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_buffer_reports_no_writes() {
        let buffer = GBuffer::new(2, 2);
        assert_eq!(buffer.report()["written"], 0);
        assert!(buffer.at(2, 0).is_none());
    }

    #[test]
    fn back_facing_light_adds_nothing() {
        let mut buffer = GBuffer::new(2, 2);
        buffer.write(0, 0, [100, 100, 100], Vec3::UP, 1.0);
        let behind = DirectionalLight::new(Vec3::UP, Vec3::ONE, 1.0).unwrap();
        let lit = deferred_lighting(&buffer, &[behind], Vec3::ZERO).unwrap();
        assert_eq!(lit.pixel(0, 0), [0, 0, 0]);
    }
}
