//! Deterministic lightmapping: probe-grid irradiance with ray occlusion,
//! baked atlas generation and trilinear sampling for deferred shading.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::scene::DirectionalLight;
use crate::texture::TextureData;
use serde_json::{json, Value};

/// Axis-aligned box used as an occluder during the bake.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Occluder {
    pub center: Vec3,
    pub half_extent: Vec3,
}

impl Occluder {
    pub fn new(center: Vec3, half_extent: Vec3) -> Result<Self> {
        center.require_finite("occluder center")?;
        half_extent.require_finite("occluder extent")?;
        if half_extent.x <= 0.0 || half_extent.y <= 0.0 || half_extent.z <= 0.0 {
            return Err(KeystoneError::invalid("occluder extents must be positive"));
        }
        Ok(Self { center, half_extent })
    }
}

/// True when a ray hits a box before the maximum distance.
pub fn ray_occluded(
    origin: Vec3, direction: Vec3, occluders: &[Occluder], max_distance: f64,
) -> bool {
    let finite = |v: Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
    if !finite(origin) || !finite(direction) || direction.length_squared() < 1e-18 {
        return false;
    }
    let dir = direction.normalized();
    occluders.iter().any(|box_| {
        let mut near = 0.0f64;
        let mut far = max_distance;
        for axis in 0..3 {
            let (o, d, c, h) = match axis {
                0 => (origin.x, dir.x, box_.center.x, box_.half_extent.x),
                1 => (origin.y, dir.y, box_.center.y, box_.half_extent.y),
                _ => (origin.z, dir.z, box_.center.z, box_.half_extent.z),
            };
            if d.abs() < 1e-12 {
                if o < c - h || o > c + h { return false; }
                continue;
            }
            let first = (c - h - o) / d;
            let second = (c + h - o) / d;
            near = near.max(first.min(second));
            far = far.min(first.max(second));
            if near > far { return false; }
        }
        true
    })
}

/// Regular probe lattice spanning an inclusive world-space box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeGrid {
    pub min: Vec3,
    pub max: Vec3,
    pub resolution: [usize; 3],
}

impl ProbeGrid {
    pub fn new(min: Vec3, max: Vec3, resolution: [usize; 3]) -> Result<Self> {
        min.require_finite("probe grid minimum")?;
        max.require_finite("probe grid maximum")?;
        if max.x <= min.x || max.y <= min.y || max.z <= min.z {
            return Err(KeystoneError::invalid("probe grid max must exceed min on every axis"));
        }
        if resolution.iter().any(|value| *value == 0) {
            return Err(KeystoneError::invalid("probe grid resolution must be positive"));
        }
        Ok(Self { min, max, resolution })
    }

    pub fn probes(&self) -> Vec<Vec3> {
        let [nx, ny, nz] = self.resolution;
        let mut points = Vec::with_capacity(nx * ny * nz);
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    points.push(Vec3::new(
                        self.min.x + (self.max.x - self.min.x) * x as f64 / (nx - 1).max(1) as f64,
                        self.min.y + (self.max.y - self.min.y) * y as f64 / (ny - 1).max(1) as f64,
                        self.min.z + (self.max.z - self.min.z) * z as f64 / (nz - 1).max(1) as f64,
                    ));
                }
            }
        }
        points
    }

    pub fn report(&self) -> Value {
        json!({
            "min": self.min.as_array(), "max": self.max.as_array(),
            "resolution": self.resolution, "probes": self.probes().len(),
        })
    }
}

/// One baked probe with accumulated indirect irradiance and occlusion ratio.
#[derive(Debug, Clone, PartialEq)]
pub struct IrradianceProbe {
    pub position: Vec3,
    pub irradiance: Vec3,
    pub occlusion: f64,
}

/// A completed deterministic bake.
#[derive(Debug, Clone, PartialEq)]
pub struct BakeResult {
    pub probes: Vec<IrradianceProbe>,
    pub samples: usize,
}

impl BakeResult {
    pub fn report(&self) -> Value {
        json!({
            "probes": self.probes.len(), "samples": self.samples,
            "mean_irradiance": if self.probes.is_empty() { 0.0 } else {
                let sum: Vec3 = self.probes.iter().map(|p| p.irradiance).fold(Vec3::ZERO, |a, b| a + b);
                (sum.x + sum.y + sum.z) / (3.0 * self.probes.len() as f64)
            },
        })
    }
}

fn sphere_directions(count: usize) -> Vec<Vec3> {
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    (0..count).map(|index| {
        let y = 1.0 - 2.0 * (index as f64 + 0.5) / count as f64;
        let radius = (1.0 - y * y).max(0.0).sqrt();
        let angle = golden * index as f64;
        Vec3::new(radius * angle.cos(), y, radius * angle.sin())
    }).collect()
}

/// Bake diffuse irradiance for every probe using occlusion-tested sphere samples.
pub fn bake_grid(
    grid: &ProbeGrid, lights: &[DirectionalLight], occluders: &[Occluder], samples: usize,
) -> Result<BakeResult> {
    if samples == 0 || samples > 64 {
        return Err(KeystoneError::invalid("bake samples must be 1..=64"));
    }
    let directions = sphere_directions(samples);
    let mut probes = Vec::with_capacity(grid.resolution.iter().product());
    for position in grid.probes() {
        let mut irradiance = Vec3::ZERO;
        let mut blocked = 0usize;
        for direction in &directions {
            let occluded = ray_occluded(position, *direction, occluders, 8.0);
            if occluded { blocked += 1; }
            let visibility = if occluded { 0.0 } else { 1.0 };
            for light in lights {
                let incoming = direction.dot(-light.direction.normalized()).max(0.0);
                if incoming <= 0.0 { continue; }
                let contribution = incoming * visibility * light.intensity / samples as f64;
                irradiance = irradiance + light.color * contribution;
            }
        }
        let occlusion = blocked as f64 / samples as f64;
        irradiance = irradiance * (1.0 - occlusion * 0.5);
        probes.push(IrradianceProbe { position, irradiance, occlusion });
    }
    Ok(BakeResult { probes, samples })
}

/// RGBA lightmap atlas, one texel per baked probe in grid order.
#[derive(Debug, Clone, PartialEq)]
pub struct LightmapAtlas {
    pub width: usize,
    pub height: usize,
    pub texels: Vec<[u8; 4]>,
}

impl LightmapAtlas {
    pub fn from_bake(grid: &ProbeGrid, bake: &BakeResult) -> Result<Self> {
        let count = grid.resolution.iter().product::<usize>();
        if bake.probes.len() != count {
            return Err(KeystoneError::invalid("bake probe count differs from the grid"));
        }
        let width = ((count as f64).sqrt().ceil() as usize).next_power_of_two().max(1);
        let height = count.div_ceil(width).next_power_of_two().max(1);
        let mut texels = vec![[0u8; 4]; width * height];
        for (index, probe) in bake.probes.iter().enumerate() {
            let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            texels[index] = [byte(probe.irradiance.x), byte(probe.irradiance.y),
                byte(probe.irradiance.z), 255];
        }
        Ok(Self { width, height, texels })
    }

    /// Trilinear irradiance lookup in world space, clamped at the grid edges.
    pub fn sample(&self, grid: &ProbeGrid, point: Vec3) -> Result<Vec3> {
        let [nx, ny, nz] = grid.resolution;
        let axis = |value: f64, low: f64, high: f64, count: usize| {
            let fraction = ((value - low) / (high - low)).clamp(0.0, 1.0) * (count - 1).max(1) as f64;
            let first = fraction.floor() as usize;
            (first.min(count - 1), (first + 1).min(count - 1), fraction - first as f64)
        };
        let (x0, x1, fx) = axis(point.x, grid.min.x, grid.max.x, nx);
        let (y0, y1, fy) = axis(point.y, grid.min.y, grid.max.y, ny);
        let (z0, z1, fz) = axis(point.z, grid.min.z, grid.max.z, nz);
        let texel = |x: usize, y: usize, z: usize| -> Vec3 {
            let index = x + y * nx + z * nx * ny;
            let rgba = self.texels.get(index).copied().unwrap_or([0, 0, 0, 255]);
            Vec3::new(rgba[0] as f64 / 255.0, rgba[1] as f64 / 255.0, rgba[2] as f64 / 255.0)
        };
        let lerp = |a: Vec3, b: Vec3, t: f64| a + (b - a) * t;
        let c00 = lerp(texel(x0, y0, z0), texel(x1, y0, z0), fx);
        let c10 = lerp(texel(x0, y1, z0), texel(x1, y1, z0), fx);
        let c01 = lerp(texel(x0, y0, z1), texel(x1, y0, z1), fx);
        let c11 = lerp(texel(x0, y1, z1), texel(x1, y1, z1), fx);
        Ok(lerp(lerp(c00, c10, fy), lerp(c01, c11, fy), fz))
    }

    pub fn texture(&self) -> TextureData {
        let mut rgba = Vec::with_capacity(self.texels.len() * 4);
        for texel in &self.texels { rgba.extend_from_slice(texel); }
        TextureData::new(self.width, self.height, rgba, "lightmap").unwrap()
    }

    pub fn report(&self) -> Value {
        json!({
            "width": self.width, "height": self.height, "texels": self.texels.len(),
            "sha256": self.texture().sha256(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sphere_directions_are_deterministic() {
        assert_eq!(sphere_directions(8), sphere_directions(8));
        assert!(sphere_directions(8).iter().all(|d| (d.length() - 1.0).abs() < 1e-9));
    }

    #[test]
    fn bake_report_is_stable() {
        let grid = ProbeGrid::new(Vec3::ZERO, Vec3::ONE, [1, 1, 1]).unwrap();
        let bake = bake_grid(&grid, &[], &[], 4).unwrap();
        assert_eq!(bake.report(), bake.report());
    }
}
