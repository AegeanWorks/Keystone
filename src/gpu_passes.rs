//! Finer-grained GPU passes: post, bloom, shadow, sprites and instancing.
//! Rust ports of `keystone/gpu/{post,bloom,shadow,sprites,instancing}.py`.

use crate::error::{KeystoneError, Result};
use crate::gpu::InstanceBuffer;
use crate::math3d::{Mat4, Vec3};
use crate::scene::Sprite;
use serde_json::{json, Value};

/// Post-processing color grade pass.
#[derive(Debug, Clone, PartialEq)]
pub struct PostPass {
    pub enabled: bool,
    pub tone: String,
    pub exposure: f64,
    pub vignette: f64,
    pub anti_alias: String,
}

impl Default for PostPass {
    fn default() -> Self {
        Self {
            enabled: true, tone: "none".to_string(), exposure: 1.12,
            vignette: 0.28, anti_alias: "none".to_string(),
        }
    }
}

impl PostPass {
    pub fn new(enabled: bool, tone: &str, exposure: f64, vignette: f64, anti_alias: &str) -> Result<Self> {
        if !matches!(tone, "none" | "reinhard" | "aces") { return Err(KeystoneError::invalid("post tone must be none, reinhard or aces")); }
        if !matches!(anti_alias, "none" | "fxaa") { return Err(KeystoneError::invalid("post anti_alias must be none or fxaa")); }
        if !exposure.is_finite() || exposure < 0.0 { return Err(KeystoneError::invalid("post exposure must be non-negative")); }
        if !vignette.is_finite() || !(0.0..=1.0).contains(&vignette) { return Err(KeystoneError::invalid("post vignette must be in [0, 1]")); }
        Ok(Self { enabled, tone: tone.to_string(), exposure, vignette, anti_alias: anti_alias.to_string() })
    }

    /// Apply exposure and an optional Reinhard/ACES tone curve to one linear color.
    pub fn shade(&self, color: Vec3) -> Vec3 {
        let exposed = color * self.exposure;
        let mapped = match self.tone.as_str() {
            "reinhard" => {
                let denominator = Vec3::ONE + exposed;
                Vec3::new(
                    exposed.x / denominator.x,
                    exposed.y / denominator.y,
                    exposed.z / denominator.z,
                )
            }
            "aces" => {
                let curve = |value: f64| -> f64 {
                    let a = value * (2.51 * value + 0.03);
                    let b = value * (2.43 * value + 0.59) + 0.14;
                    (a / b).clamp(0.0, 1.0)
                };
                Vec3::new(curve(exposed.x), curve(exposed.y), curve(exposed.z))
            }
            _ => exposed,
        };
        mapped * (1.0 - self.vignette * 0.5)
    }

    /// Apply this pass's anti-alias mode to a packed RGB readback. Disabled
    /// passes and `anti_alias: "none"` return a byte-for-byte copy.
    pub fn apply_fxaa(&self, pixels: &[u8], width: usize, height: usize) -> Result<Vec<u8>> {
        if self.enabled && self.anti_alias == "fxaa" {
            crate::fxaa::filter_rgb(pixels, width, height, crate::fxaa::DEFAULT_EDGE_THRESHOLD)
        } else {
            Ok(pixels.to_vec())
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"enabled": self.enabled, "tone": self.tone, "exposure": self.exposure,
               "vignette": self.vignette, "anti_alias": self.anti_alias})
    }
}

/// Bloom glow pass with a luminance threshold.
#[derive(Debug, Clone, PartialEq)]
pub struct BloomPass {
    pub enabled: bool,
    pub threshold: f64,
    pub intensity: f64,
}

impl Default for BloomPass {
    fn default() -> Self { Self { enabled: true, threshold: 0.8, intensity: 0.6 } }
}

impl BloomPass {
    pub fn new(enabled: bool, threshold: f64, intensity: f64) -> Result<Self> {
        if !threshold.is_finite() || threshold < 0.0 { return Err(KeystoneError::invalid("bloom threshold must be non-negative")); }
        if !intensity.is_finite() || intensity < 0.0 { return Err(KeystoneError::invalid("bloom intensity must be non-negative")); }
        Ok(Self { enabled, threshold, intensity })
    }

    pub fn contribution(&self, color: Vec3) -> f64 {
        if !self.enabled { return 0.0; }
        let luma = 0.2126 * color.x + 0.7152 * color.y + 0.0722 * color.z;
        if luma <= self.threshold { 0.0 } else { (luma - self.threshold) * self.intensity }
    }
}

/// Directional shadow map descriptor.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowPass {
    pub enabled: bool,
    pub size: usize,
    pub bias: f64,
}

impl Default for ShadowPass {
    fn default() -> Self { Self { enabled: true, size: 1024, bias: 0.005 } }
}

impl ShadowPass {
    pub fn new(enabled: bool, size: usize, bias: f64) -> Result<Self> {
        if size == 0 || !size.is_power_of_two() { return Err(KeystoneError::invalid("shadow size must be a positive power of two")); }
        if !bias.is_finite() || bias < 0.0 { return Err(KeystoneError::invalid("shadow bias must be non-negative")); }
        Ok(Self { enabled, size, bias })
    }

    /// Light-space view-projection for a directional light and scene bounds.
    pub fn light_matrix(&self, direction: Vec3, center: Vec3, extent: f64) -> Result<Mat4> {
        if !self.enabled { return Ok(Mat4::identity()); }
        if direction.length_squared() < 1e-12 { return Err(KeystoneError::invalid("shadow light direction must be non-zero")); }
        let unit = direction.normalized();
        let eye = center - unit * extent * 2.0;
        let up = if unit.y.abs() > 0.99 { Vec3::FORWARD } else { Vec3::UP };
        let view = Mat4::look_at(eye, center, up)?;
        let projection = Mat4::orthographic(-extent, extent, -extent, extent, 0.1, extent * 4.0)?;
        Ok(projection * view)
    }

    pub fn to_json(&self) -> Value {
        json!({"enabled": self.enabled, "size": self.size, "bias": self.bias})
    }
}

/// Sprite buffer for camera-facing quads.
#[derive(Debug, Default)]
pub struct SpriteBuffer {
    sprites: Vec<Sprite>,
}

impl SpriteBuffer {
    pub fn new() -> Self { Self::default() }

    pub fn push(&mut self, sprite: Sprite) { self.sprites.push(sprite); }
    pub fn len(&self) -> usize { self.sprites.len() }
    pub fn is_empty(&self) -> bool { self.sprites.is_empty() }
    pub fn sprites(&self) -> &[Sprite] { &self.sprites }

    pub fn draw_report(&self) -> Value {
        json!({"sprite_calls": if self.is_empty() { 0 } else { 1 }, "sprites": self.len()})
    }
}

/// Instanced draw descriptor over a shared GPU mesh.
#[derive(Debug)]
pub struct InstancedDraw {
    pub instances: InstanceBuffer,
}

impl InstancedDraw {
    pub fn new() -> Self { Self { instances: InstanceBuffer::new() } }

    pub fn draw_report(&self) -> Value {
        json!({
            "instanced_calls": if self.instances.is_empty() { 0 } else { 1 },
            "instances": self.instances.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_fxaa_mode_actually_filters_pixels() {
        let mut pixels = Vec::new();
        for _ in 0..4 {
            pixels.extend_from_slice(&[0, 0, 0]);
            pixels.extend_from_slice(&[255, 255, 255]);
        }
        let none = PostPass::new(true, "none", 1.0, 0.0, "none").unwrap();
        assert_eq!(none.apply_fxaa(&pixels, 2, 4).unwrap(), pixels);
        let fxaa = PostPass::new(true, "none", 1.0, 0.0, "fxaa").unwrap();
        let smoothed = fxaa.apply_fxaa(&pixels, 2, 4).unwrap();
        assert!(smoothed[0] > pixels[0]);
        assert!(smoothed[3] < pixels[3]);
        let disabled = PostPass::new(false, "none", 1.0, 0.0, "fxaa").unwrap();
        assert_eq!(disabled.apply_fxaa(&pixels, 2, 4).unwrap(), pixels);
    }

    #[test]
    fn post_tones_and_bloom() {
        let post = PostPass::default();
        let shaded = post.shade(Vec3::ONE);
        assert!(shaded.x > 0.0 && shaded.x < 2.0);
        let reinhard = PostPass::new(true, "reinhard", 1.0, 0.0, "none").unwrap();
        assert!(reinhard.shade(Vec3::ONE).x < 1.0);
        assert!(PostPass::new(true, "bad", 1.0, 0.0, "none").is_err());
        let bloom = BloomPass::default();
        assert_eq!(bloom.contribution(Vec3::ZERO), 0.0);
        assert!(bloom.contribution(Vec3::ONE) > 0.0);
    }

    #[test]
    fn shadow_sprites_and_instancing() {
        let shadow = ShadowPass::default();
        assert!(shadow.light_matrix(Vec3::new(0.0, -1.0, 0.0), Vec3::ZERO, 5.0).is_ok());
        assert!(ShadowPass::new(true, 3, 0.0).is_err());
        let mut sprites = SpriteBuffer::new();
        sprites.push(Sprite::default());
        assert_eq!(sprites.draw_report()["sprites"], 1);
        let mut draw = InstancedDraw::new();
        assert_eq!(draw.draw_report()["instanced_calls"], 0);
        draw.instances.push([0.0; 16], [0.0; 9]).unwrap();
        assert_eq!(draw.draw_report()["instances"], 1);
    }
}
