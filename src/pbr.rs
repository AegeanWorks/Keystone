//! Pure-Rust physically-based shading reference.
//!
//! This module is the executable specification for the GPU PBR shader: it is
//! built with default features (no wgpu), so BRDF parity can be tested offline
//! without a display or adapter. `gpu_device` consumes [`PbrUniforms::pack`]
//! and nothing in this module depends on a rendering backend.

use crate::error::{KeystoneError, Result};
use crate::geometry::Material;
use crate::math3d::{Mat4, Vec3};
use crate::scene::{PointLight, PostSettings, Scene};
use std::f64::consts::PI;

/// Maximum number of point lights forwarded to the GPU in one draw.
pub const MAX_POINT_LIGHTS: usize = 4;

/// Immutable, validated surface description used by shading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    pub base_color: Vec3,
    pub metallic: f64,
    pub roughness: f64,
    pub emissive: Vec3,
    pub opacity: f64,
}

impl Surface {
    pub fn new(base_color: Vec3, metallic: f64, roughness: f64, emissive: Vec3) -> Result<Self> {
        base_color.require_finite("base color")?;
        emissive.require_finite("emissive")?;
        if !metallic.is_finite() || !(0.0..=1.0).contains(&metallic) {
            return Err(KeystoneError::invalid("metallic must be in [0, 1]"));
        }
        if !roughness.is_finite() || !(0.0..=1.0).contains(&roughness) {
            return Err(KeystoneError::invalid("roughness must be in [0, 1]"));
        }
        Ok(Self { base_color, metallic, roughness, emissive, opacity: 1.0 })
    }

    pub fn with_opacity(mut self, opacity: f64) -> Result<Self> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(KeystoneError::invalid("surface opacity must be finite and within [0, 1]"));
        }
        self.opacity = opacity;
        Ok(self)
    }

    pub fn from_material(material: &Material) -> Result<Self> {
        Self::new(material.color, material.metallic, material.roughness, material.emissive)?
            .with_opacity(material.opacity)
    }
}

/// One light contribution at a shaded point (direction points toward the light).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightSample {
    pub direction: Vec3,
    pub radiance: Vec3,
    pub visibility: f64,
}

impl LightSample {
    pub fn new(direction: Vec3, radiance: Vec3) -> Result<Self> {
        radiance.require_finite("radiance")?;
        let normalized = direction.normalized();
        if normalized.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("light direction must be non-zero"));
        }
        Ok(Self { direction: normalized, radiance, visibility: 1.0 })
    }

    pub fn with_visibility(self, visibility: f64) -> Result<Self> {
        if !visibility.is_finite() || !(0.0..=1.0).contains(&visibility) {
            return Err(KeystoneError::invalid("visibility must be in [0, 1]"));
        }
        Ok(Self { visibility, ..self })
    }
}

/// Deterministic tone-mapping operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneMapping {
    None,
    Reinhard,
    Aces,
}

impl ToneMapping {
    pub fn as_str(&self) -> &'static str {
        match self { Self::None => "none", Self::Reinhard => "reinhard", Self::Aces => "aces" }
    }

    pub fn from_post(post: &PostSettings) -> Self {
        match post.tone.as_str() {
            "reinhard" => Self::Reinhard,
            "aces" => Self::Aces,
            _ => Self::None,
        }
    }
}

/// Trowbridge-Reitz (GGX) normal distribution function.
pub fn distribution_ggx(n_dot_h: f64, roughness: f64) -> f64 {
    let alpha = roughness * roughness;
    let alpha_squared = alpha * alpha;
    let denominator = n_dot_h * n_dot_h * (alpha_squared - 1.0) + 1.0;
    if denominator.abs() < 1e-12 { return 0.0; }
    alpha_squared / (PI * denominator * denominator)
}

/// Schlick-GGX geometry term for direct lighting.
pub fn geometry_schlick_ggx(n_dot_v: f64, roughness: f64) -> f64 {
    let remapped = roughness + 1.0;
    let k = (remapped * remapped) / 8.0;
    let denominator = n_dot_v * (1.0 - k) + k;
    if denominator.abs() < 1e-12 { return 0.0; }
    n_dot_v / denominator
}

pub fn geometry_smith(n_dot_v: f64, n_dot_l: f64, roughness: f64) -> f64 {
    geometry_schlick_ggx(n_dot_v, roughness) * geometry_schlick_ggx(n_dot_l, roughness)
}

pub fn fresnel_schlick(cos_theta: f64, f0: Vec3) -> Vec3 {
    let factor = (1.0 - cos_theta.clamp(0.0, 1.0)).powi(5);
    Vec3::new(
        f0.x + (1.0 - f0.x) * factor,
        f0.y + (1.0 - f0.y) * factor,
        f0.z + (1.0 - f0.z) * factor,
    )
}

/// Reflected radiance for a single light (Cook-Torrance GGX metal/rough).
pub fn shade_direct(surface: &Surface, normal: Vec3, view: Vec3, light: &LightSample) -> Result<Vec3> {
    let n_dot_l = normal.dot(light.direction);
    let n_dot_v = normal.dot(view);
    if n_dot_l <= 0.0 || n_dot_v <= 0.0 { return Ok(Vec3::ZERO); }

    let half_vector = (view + light.direction).normalized();
    if half_vector.length_squared() < 1e-12 { return Ok(Vec3::ZERO); }
    let n_dot_h = normal.dot(half_vector).max(0.0);
    let v_dot_h = view.dot(half_vector).max(0.0);

    let f0 = Vec3::new(
        0.04 * (1.0 - surface.metallic) + surface.base_color.x * surface.metallic,
        0.04 * (1.0 - surface.metallic) + surface.base_color.y * surface.metallic,
        0.04 * (1.0 - surface.metallic) + surface.base_color.z * surface.metallic,
    );
    let fresnel = fresnel_schlick(v_dot_h, f0);
    let distribution = distribution_ggx(n_dot_h, surface.roughness);
    let geometry = geometry_smith(n_dot_v, n_dot_l, surface.roughness);
    let denominator = 4.0 * n_dot_v * n_dot_l;
    let specular = if denominator.abs() < 1e-12 {
        Vec3::ZERO
    } else {
        Vec3::new(
            distribution * geometry * fresnel.x / denominator,
            distribution * geometry * fresnel.y / denominator,
            distribution * geometry * fresnel.z / denominator,
        )
    };
    let diffuse_factor = (1.0 - surface.metallic) / PI;
    let diffuse = Vec3::new(
        (1.0 - fresnel.x) * surface.base_color.x * diffuse_factor,
        (1.0 - fresnel.y) * surface.base_color.y * diffuse_factor,
        (1.0 - fresnel.z) * surface.base_color.z * diffuse_factor,
    );
    let scale = n_dot_l * light.visibility;
    Ok(Vec3::new(
        (diffuse.x + specular.x) * light.radiance.x * scale,
        (diffuse.y + specular.y) * light.radiance.y * scale,
        (diffuse.z + specular.z) * light.radiance.z * scale,
    ))
}

/// Sum of all light contributions in slice order, plus emissive.
pub fn shade(surface: &Surface, normal: Vec3, view: Vec3, lights: &[LightSample]) -> Result<Vec3> {
    let mut result = surface.emissive;
    for light in lights {
        let contribution = shade_direct(surface, normal, view, light)?;
        result = result + contribution;
    }
    result.require_finite("shaded radiance")?;
    Ok(result)
}

/// Deterministically gather the directional light then up to
/// [`MAX_POINT_LIGHTS`] point lights with quadratic falloff.
pub fn lights_from_scene(scene: &Scene, point: Vec3) -> Result<Vec<LightSample>> {
    let light = &scene.light;
    let mut samples = vec![LightSample::new(
        light.direction * -1.0,
        light.color * light.intensity,
    )?];
    for source in scene.point_lights.iter().take(MAX_POINT_LIGHTS) {
        samples.push(point_light_sample(source, point)?);
    }
    Ok(samples)
}

fn point_light_sample(source: &PointLight, point: Vec3) -> Result<LightSample> {
    let delta = source.position - point;
    let distance = delta.length();
    let direction = if distance > 1e-6 { delta / distance } else { Vec3::UP };
    let attenuation = if source.radius <= 0.0 {
        0.0
    } else {
        let normalized = (distance / source.radius).min(1.0);
        (1.0 - normalized) * (1.0 - normalized)
    };
    LightSample::new(direction, source.color * source.intensity * attenuation)
}

pub fn tone_map(linear: Vec3, mapping: ToneMapping, exposure: f64) -> Result<Vec3> {
    if !exposure.is_finite() || exposure < 0.0 {
        return Err(KeystoneError::invalid("exposure must be finite and non-negative"));
    }
    let exposed = linear * exposure;
    let map = |value: f64| -> f64 {
        let mapped = match mapping {
            ToneMapping::None => value,
            ToneMapping::Reinhard => value / (1.0 + value),
            ToneMapping::Aces => {
                (value * (2.51 * value + 0.03)) / (value * (2.43 * value + 0.59) + 0.14)
            }
        };
        mapped.clamp(0.0, 1.0)
    };
    Ok(Vec3::new(map(exposed.x).max(0.0), map(exposed.y).max(0.0), map(exposed.z).max(0.0)))
}

/// 128-float per-node GPU uniform block (512-byte dynamic-offset stride).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PbrUniforms {
    surface: Surface,
    camera: Vec3,
    light_direction: Vec3,
    light_color: Vec3,
    light_intensity: f64,
    ambient: Vec3,
    tone: ToneMapping,
    exposure: f64,
}

impl PbrUniforms {
    pub fn new(surface: Surface, camera: Vec3, light_direction: Vec3) -> Result<Self> {
        let direction = light_direction.normalized();
        if direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("light direction must be non-zero"));
        }
        Ok(Self {
            surface, camera,
            light_direction: direction,
            light_color: Vec3::ONE,
            light_intensity: 1.0,
            ambient: Vec3::ZERO,
            tone: ToneMapping::None,
            exposure: 1.0,
        })
    }

    pub fn with_tone(self, tone: ToneMapping, exposure: f64) -> Result<Self> {
        if !exposure.is_finite() || exposure < 0.0 {
            return Err(KeystoneError::invalid("exposure must be finite and non-negative"));
        }
        Ok(Self { tone, exposure, ..self })
    }

    pub fn pack(&self) -> [f32; 128] {
        let mut packed = [0f32; 128];
        for (slot, value) in Mat4::identity().m.iter().enumerate() {
            packed[slot] = *value as f32;
        }
        for (slot, value) in Mat4::identity().m.iter().enumerate() {
            packed[16 + slot] = *value as f32;
        }
        packed[32] = self.surface.base_color.x as f32;
        packed[33] = self.surface.base_color.y as f32;
        packed[34] = self.surface.base_color.z as f32;
        packed[35] = self.surface.metallic as f32;
        packed[36] = self.surface.emissive.x as f32;
        packed[37] = self.surface.emissive.y as f32;
        packed[38] = self.surface.emissive.z as f32;
        packed[39] = self.surface.roughness as f32;
        packed[40] = self.camera.x as f32;
        packed[41] = self.camera.y as f32;
        packed[42] = self.camera.z as f32;
        packed[43] = 1.0;
        packed[44] = self.light_direction.x as f32;
        packed[45] = self.light_direction.y as f32;
        packed[46] = self.light_direction.z as f32;
        packed[47] = self.light_intensity as f32;
        packed[48] = self.light_color.x as f32;
        packed[49] = self.light_color.y as f32;
        packed[50] = self.light_color.z as f32;
        packed[51] = 1.0;
        packed[52] = self.ambient.x as f32;
        packed[53] = self.ambient.y as f32;
        packed[54] = self.ambient.z as f32;
        packed[55] = match self.tone {
            ToneMapping::None => 0.0,
            ToneMapping::Reinhard => 1.0,
            ToneMapping::Aces => 2.0,
        };
        packed[56] = self.exposure as f32;
        packed[59] = self.surface.opacity as f32;
        packed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_layout_is_stable() {
        let surface = Surface::new(Vec3::new(0.2, 0.4, 0.6), 0.25, 0.4, Vec3::ZERO).unwrap();
        let uniforms = PbrUniforms::new(surface, Vec3::UP, Vec3::UP).unwrap();
        let packed = uniforms.pack();
        assert_eq!(packed.len(), 128);
        assert!((packed[32] - 0.2).abs() < 1e-6);
        assert!((packed[35] - 0.25).abs() < 1e-6);
        assert!((packed[43] - 1.0).abs() < 1e-6);
    }
}
