//! Deterministic clustered many-light culling with GI probe sampling.

use crate::error::{KeystoneError, Result};
use crate::lightmapping::{LightmapAtlas, ProbeGrid};
use crate::math3d::Vec3;
use serde_json::{json, Value};
use std::time::Instant;

/// A bounded point light used by cluster culling.
#[derive(Debug, Clone, PartialEq)]
pub struct PointLight {
    pub position: Vec3,
    pub radius: f64,
    pub color: Vec3,
    pub intensity: f64,
}

impl PointLight {
    pub fn new(position: Vec3, radius: f64, color: Vec3, intensity: f64) -> Result<Self> {
        position.require_finite("light position")?;
        color.require_finite("light color")?;
        if !radius.is_finite() || radius <= 0.0 || !intensity.is_finite() || intensity < 0.0 {
            return Err(KeystoneError::invalid("light radius/intensity must be finite and positive"));
        }
        Ok(Self { position, radius, color, intensity })
    }
}

/// World-space cluster grid over an authored bounds box.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterGrid {
    min: Vec3,
    max: Vec3,
    tiles: [usize; 3],
}

impl ClusterGrid {
    pub fn new(min: Vec3, max: Vec3, tiles: [usize; 3]) -> Result<Self> {
        min.require_finite("cluster minimum")?;
        max.require_finite("cluster maximum")?;
        if max.x <= min.x || max.y <= min.y || max.z <= min.z {
            return Err(KeystoneError::invalid("cluster maximum must exceed minimum"));
        }
        if tiles.iter().any(|count| *count == 0) {
            return Err(KeystoneError::invalid("cluster tile counts must be positive"));
        }
        Ok(Self { min, max, tiles })
    }

    pub fn cluster_index(&self, point: Vec3) -> Option<usize> {
        let axes = [
            (point.x - self.min.x) / (self.max.x - self.min.x),
            (point.y - self.min.y) / (self.max.y - self.min.y),
            (point.z - self.min.z) / (self.max.z - self.min.z),
        ];
        if axes.iter().any(|value| *value < 0.0 || *value >= 1.0) { return None; }
        let cell = [
            (axes[0] * self.tiles[0] as f64).floor() as usize,
            (axes[1] * self.tiles[1] as f64).floor() as usize,
            (axes[2] * self.tiles[2] as f64).floor() as usize,
        ];
        Some(cell[0] + cell[1] * self.tiles[0] + cell[2] * self.tiles[0] * self.tiles[1])
    }

    pub fn cluster_count(&self) -> usize { self.tiles[0] * self.tiles[1] * self.tiles[2] }

    pub fn cluster_bounds(&self, index: usize) -> Option<(Vec3, Vec3)> {
        let total = self.tiles[0] * self.tiles[1] * self.tiles[2];
        if index >= total { return None; }
        let x = index % self.tiles[0];
        let y = (index / self.tiles[0]) % self.tiles[1];
        let z = index / (self.tiles[0] * self.tiles[1]);
        let step = [
            (self.max.x - self.min.x) / self.tiles[0] as f64,
            (self.max.y - self.min.y) / self.tiles[1] as f64,
            (self.max.z - self.min.z) / self.tiles[2] as f64,
        ];
        Some((
            Vec3::new(self.min.x + x as f64 * step[0],
                self.min.y + y as f64 * step[1], self.min.z + z as f64 * step[2]),
            Vec3::new(self.min.x + (x + 1) as f64 * step[0],
                self.min.y + (y + 1) as f64 * step[1], self.min.z + (z + 1) as f64 * step[2]),
        ))
    }

    fn sphere_hits_box(&self, light: &PointLight, min: Vec3, max: Vec3) -> bool {
        let center = [light.position.x, light.position.y, light.position.z];
        let low = [min.x, min.y, min.z];
        let high = [max.x, max.y, max.z];
        let mut squared = 0.0;
        for axis in 0..3 {
            let nearest = center[axis].clamp(low[axis], high[axis]);
            let delta = center[axis] - nearest;
            squared += delta * delta;
        }
        squared <= light.radius * light.radius
    }

    /// Deterministic culling: one sorted light index list per cluster.
    pub fn cull(&self, lights: &[PointLight]) -> Result<Vec<Vec<usize>>> {
        let total = self.tiles[0] * self.tiles[1] * self.tiles[2];
        let mut assignment = Vec::with_capacity(total);
        for index in 0..total {
            let (min, max) = self.cluster_bounds(index).unwrap();
            let found = (0..lights.len())
                .filter(|light_index| self.sphere_hits_box(&lights[*light_index], min, max))
                .collect();
            assignment.push(found);
        }
        Ok(assignment)
    }

    pub fn report(&self) -> Value {
        json!({
            "clusters": self.tiles[0] * self.tiles[1] * self.tiles[2],
            "tiles": self.tiles,
        })
    }
}

/// Shade one sample with the lights visible in its cluster plus baked GI.
pub fn shade_point(
    grid: &ClusterGrid, lights: &[PointLight], probe_grid: &ProbeGrid,
    atlas: &LightmapAtlas, point: Vec3, normal: Vec3, albedo: [u8; 3], ambient: [f64; 3],
) -> [u8; 3] {
    let mut rgb = ambient;
    if let Some(index) = grid.cluster_index(point) {
        if let Some((min, max)) = grid.cluster_bounds(index) {
            for light in lights {
                if grid.sphere_hits_box(light, min, max) {
                    let offset = light.position - point;
                    let distance = offset.length();
                    if distance < light.radius && distance > 1e-9 {
                        let falloff = (1.0 - distance / light.radius).powi(2);
                        let ndl = normal.dot(offset.normalized()).max(0.0);
                        let energy = light.intensity * falloff * ndl;
                        rgb[0] += light.color.x * energy;
                        rgb[1] += light.color.y * energy;
                        rgb[2] += light.color.z * energy;
                    }
                }
            }
        }
    }
    let gi = atlas.sample(probe_grid, point).unwrap_or(Vec3::ZERO);
    rgb[0] += gi.x;
    rgb[1] += gi.y;
    rgb[2] += gi.z;
    let byte = |channel: usize| {
        (albedo[channel] as f64 * rgb[channel]).round().clamp(0.0, 255.0) as u8
    };
    [byte(0), byte(1), byte(2)]
}

/// WGSL compute shader that culls point lights into cluster lists.
/// Each invocation handles one cluster and appends matching light indices
/// into a bounded storage-buffer list using an atomic counter.
pub const CLUSTER_CULL_SHADER: &str = r#"
struct Light {
    position: vec4<f32>,
    color: vec4<f32>,
};
struct ClusterBounds {
    minimum: vec4<f32>,
    maximum: vec4<f32>,
};
struct Params {
    light_count: u32,
    cluster_count: u32,
    max_per_cluster: u32,
    padding: u32,
};
@group(0) @binding(0) var<storage, read> lights: array<Light>;
@group(0) @binding(1) var<storage, read> bounds: array<ClusterBounds>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> indices: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;

fn sphere_hits_box(center: vec3<f32>, radius: f32, low: vec3<f32>, high: vec3<f32>) -> bool {
    let nearest = clamp(center, low, high);
    let delta = center - nearest;
    return dot(delta, delta) <= radius * radius;
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let cluster = id.x;
    if (cluster >= params.cluster_count) { return; }
    let low = bounds[cluster].minimum.xyz;
    let high = bounds[cluster].maximum.xyz;
    for (var index: u32 = 0u; index < params.light_count; index = index + 1u) {
        let light = lights[index];
        if (sphere_hits_box(light.position.xyz, light.position.w, low, high)) {
            let slot = atomicAdd(&counts[cluster], 1u);
            if (slot < params.max_per_cluster) {
                indices[cluster * params.max_per_cluster + slot] = index;
            }
        }
    }
}
"#;

/// Per-cluster light lists produced by the wgpu compute dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuClusterAssignment {
    pub lists: Vec<Vec<u32>>,
    pub clusters: usize,
    pub workgroup_size: u32,
    pub dispatch_groups: u32,
    pub max_per_cluster: u32,
}

impl GpuClusterAssignment {
    pub fn report(&self) -> Value {
        json!({
            "backend": "wgpu-compute", "clusters": self.clusters,
            "workgroup_size": self.workgroup_size, "dispatch_groups": self.dispatch_groups,
            "max_per_cluster": self.max_per_cluster,
        })
    }
}

/// WGSL fullscreen pass over G-buffer textures and cluster storage buffers.
pub const CLUSTERED_LIGHTING_SHADER: &str =
    include_str!("../assets/shaders/clustered_lighting.wgsl");

/// Measured clustered culling throughput.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusteredBenchmark {
    pub label: String,
    pub clusters: usize,
    pub lights: usize,
    pub median_ns: u128,
}

impl Default for ClusteredBenchmark {
    fn default() -> Self { Self { label: "clustered".to_string(), clusters: 0, lights: 0, median_ns: 0 } }
}

impl ClusteredBenchmark {
    pub fn report(&self) -> Value {
        json!({"label": self.label, "clusters": self.clusters,
            "lights": self.lights, "median_ns": self.median_ns})
    }
}

pub fn benchmark_clustered(clusters: usize, lights: usize, repeats: usize) -> ClusteredBenchmark {
    let grid = ClusterGrid::new(Vec3::ZERO, Vec3::new(10.0, 10.0, 10.0),
        [clusters.max(1), 1, 1]).unwrap();
    let sources: Vec<PointLight> = (0..lights.max(1)).map(|index| {
        PointLight::new(Vec3::new((index % 10) as f64, 1.0, 1.0), 2.0, Vec3::ONE, 1.0).unwrap()
    }).collect();
    let mut samples = Vec::with_capacity(repeats.max(1));
    for _ in 0..repeats.max(1) {
        let start = Instant::now();
        let _ = grid.cull(&sources).unwrap();
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort_unstable();
    ClusteredBenchmark { label: "clustered".to_string(), clusters, lights,
        median_ns: samples[samples.len() / 2] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cluster_report_is_stable() {
        assert_eq!(ClusterGrid::new(Vec3::ZERO, Vec3::ONE, [1, 1, 1]).unwrap().report(),
            ClusterGrid::new(Vec3::ZERO, Vec3::ONE, [1, 1, 1]).unwrap().report());
    }
}
