//! Deterministic deferred-render core: cascade shadow splits and SSAO.
//!
//! The math is pure so the headless framebuffer, the frame graph and the
//! optional wgpu path all consume identical, replay-stable settings.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Mat4, Vec3};
use crate::rng::RandomStream;
use crate::render::Framebuffer;
use serde_json::{json, Value};

/// Practical-split cascade shadow configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CascadeConfig {
    pub count: usize,
    pub near: f64,
    pub far: f64,
    pub lambda: f64,
    pub extent: f64,
}

impl CascadeConfig {
    pub fn new(count: usize, near: f64, far: f64, lambda: f64, extent: f64) -> Result<Self> {
        if count == 0 || count > 8 { return Err(KeystoneError::invalid("cascade count must be 1..=8")); }
        if !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
            return Err(KeystoneError::invalid("cascade near/far must be finite with far > near > 0"));
        }
        if !lambda.is_finite() || !(0.0..=1.0).contains(&lambda) {
            return Err(KeystoneError::invalid("cascade lambda must be within [0, 1]"));
        }
        if !extent.is_finite() || extent <= 0.0 {
            return Err(KeystoneError::invalid("cascade extent must be positive"));
        }
        Ok(Self { count, near, far, lambda, extent })
    }

    /// Consecutive near/far ranges blended from uniform and logarithmic splits.
    pub fn splits(&self) -> Vec<(f64, f64)> {
        let mut boundaries = Vec::with_capacity(self.count + 1);
        boundaries.push(self.near);
        let total = self.count as f64;
        for index in 1..self.count {
            let fraction = index as f64 / total;
            let uniform = self.near + (self.far - self.near) * fraction;
            let logarithmic = self.near * (self.far / self.near).powf(fraction);
            boundaries.push(self.lambda * uniform + (1.0 - self.lambda) * logarithmic);
        }
        boundaries.push(self.far);
        boundaries.windows(2).map(|pair| (pair[0], pair[1])).collect()
    }

    /// One light-space projection per cascade, centred on the focus point.
    pub fn light_matrices(&self, focus: Vec3, light_direction: Vec3) -> Result<Vec<Mat4>> {
        light_direction.require_finite("cascade light direction")?;
        if light_direction.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("cascade light direction must be non-zero"));
        }
        let forward = light_direction.normalized();
        self.splits().iter().map(|(_, far)| {
            let extent = self.extent + (far - self.near) * 0.5;
            let eye = focus - forward * (extent + 10.0);
            let view = Mat4::look_at(eye, focus, Vec3::UP)?;
            let projection = Mat4::orthographic(
                -extent, extent, -extent, extent, 0.1, extent * 4.0 + 10.0)?;
            Ok(projection * view)
        }).collect()
    }

    /// Index of the cascade owning a view-space distance.
    pub fn cascade_for(&self, distance: f64) -> usize {
        self.splits().iter().position(|(_, far)| distance <= *far).unwrap_or(self.count - 1)
    }

    pub fn report(&self) -> Value {
        json!({
            "count": self.count, "near": self.near, "far": self.far,
            "lambda": self.lambda, "extent": self.extent,
            "splits": self.splits().iter().map(|(near, far)| json!({"near": near, "far": far}
            )).collect::<Vec<_>>(),
        })
    }
}

/// Screen-space ambient occlusion settings for the deterministic kernel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SsaoSettings {
    pub radius: usize,
    pub samples: usize,
    pub intensity: f64,
    pub bias: f64,
    pub seed: u64,
}

impl Default for SsaoSettings {
    fn default() -> Self { Self { radius: 2, samples: 8, intensity: 0.7, bias: 0.02, seed: 1 } }
}

impl SsaoSettings {
    pub fn new(
        radius: usize, samples: usize, intensity: f64, bias: f64, seed: u64,
    ) -> Result<Self> {
        if radius == 0 || radius > 8 || samples == 0 || samples > 64 {
            return Err(KeystoneError::invalid("SSAO radius must be 1..=8 and samples 1..=64"));
        }
        if !intensity.is_finite() || !(0.0..=1.0).contains(&intensity) {
            return Err(KeystoneError::invalid("SSAO intensity must be within [0, 1]"));
        }
        if !bias.is_finite() || bias < 0.0 {
            return Err(KeystoneError::invalid("SSAO bias must be non-negative and finite"));
        }
        Ok(Self { radius, samples, intensity, bias, seed })
    }
}

/// Seeded unit-length hemisphere samples; identical seeds give identical sets.
#[derive(Debug, Clone, PartialEq)]
pub struct SsaoKernel {
    pub samples: Vec<Vec3>,
}

impl SsaoKernel {
    pub fn new(settings: &SsaoSettings) -> Result<Self> {
        let mut stream = RandomStream::new(settings.seed);
        let mut samples = Vec::with_capacity(settings.samples);
        for _ in 0..settings.samples {
            let x = stream.uniform(-1.0, 1.0)?;
            let y = stream.uniform(-1.0, 1.0)?;
            let z = stream.uniform(0.0, 1.0)?;
            let vector = Vec3::new(x, y, z);
            if vector.length_squared() < 1e-12 { continue; }
            samples.push(vector.normalized());
        }
        if samples.is_empty() { return Err(KeystoneError::invalid("SSAO kernel has no usable samples")); }
        Ok(Self { samples })
    }
}

/// Apply SSAO to a framebuffer colour using its depth buffer. Returns the
/// number of pixels whose colour changed. Pure given the same inputs.
pub fn apply_ssao(frame: &mut Framebuffer, settings: &SsaoSettings) -> Result<usize> {
    let kernel = SsaoKernel::new(settings)?;
    let radius = settings.radius as isize;
    let mut changed = 0usize;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let Some(depth) = frame.depth_at(x, y).filter(|value| value.is_finite()) else { continue; };
            let mut occluded = 0usize;
            for (index, sample) in kernel.samples.iter().enumerate() {
                let offset_x = (sample.x * radius as f64).round() as isize;
                let offset_y = (sample.y * radius as f64).round() as isize + (index % 2) as isize;
                let nx = (x as isize + offset_x).clamp(0, frame.width as isize - 1) as usize;
                let ny = (y as isize + offset_y).clamp(0, frame.height as isize - 1) as usize;
                if let Some(nearer) = frame.depth_at(nx, ny).filter(|value| value.is_finite()) {
                    if nearer < depth - settings.bias { occluded += 1; }
                }
            }
            let visibility = 1.0 - occluded as f64 / kernel.samples.len() as f64;
            let factor = 1.0 - settings.intensity * (1.0 - visibility);
            let pixel = frame.pixel(x, y);
            let shaded = [
                (pixel[0] as f64 * factor).round().clamp(0.0, 255.0) as u8,
                (pixel[1] as f64 * factor).round().clamp(0.0, 255.0) as u8,
                (pixel[2] as f64 * factor).round().clamp(0.0, 255.0) as u8,
            ];
            if shaded != pixel { frame.set_pixel(x, y, shaded); changed += 1; }
        }
    }
    Ok(changed)
}

/// Combined deferred settings shared by the frame graph and wgpu path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeferredSettings {
    pub cascades: CascadeConfig,
    pub ssao: SsaoSettings,
}

impl Default for DeferredSettings {
    fn default() -> Self {
        Self {
            cascades: CascadeConfig::new(3, 0.5, 100.0, 0.7, 12.0).unwrap(),
            ssao: SsaoSettings::default(),
        }
    }
}

impl DeferredSettings {
    pub fn new(cascades: CascadeConfig, ssao: SsaoSettings) -> Self { Self { cascades, ssao } }

    pub fn report(&self) -> Value {
        json!({
            "cascades": self.cascades.report(),
            "ssao": {
                "radius": self.ssao.radius, "samples": self.ssao.samples,
                "intensity": self.ssao.intensity, "bias": self.ssao.bias,
                "seed": self.ssao.seed,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_for_returns_expected_range() {
        let config = CascadeConfig::new(2, 1.0, 100.0, 1.0, 4.0).unwrap();
        assert_eq!(config.cascade_for(0.5), 0);
        assert_eq!(config.cascade_for(90.0), 1);
    }

    #[test]
    fn default_settings_are_well_formed() {
        let settings = DeferredSettings::default();
        assert_eq!(settings.cascades.splits().len(), 3);
        assert_eq!(SsaoKernel::new(&settings.ssao).unwrap().samples.len(), 8);
    }
}
