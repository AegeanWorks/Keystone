//! Large-scale instance streaming with deterministic LOD selection.
//!
//! Generates a reproducible 100k-instance field, assigns a detail level per
//! instance from camera distance, and exposes a packed model-matrix stream for
//! GPU instanced drawing. All selection is pure Rust and testable offline.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Mat4, Vec3};
use serde_json::{json, Value};
use std::time::Instant;

/// One streamed instance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub id: u32,
    pub position: Vec3,
    pub scale: f64,
}

/// A deterministic field of instances arranged in a grid.
#[derive(Debug, Clone)]
pub struct InstanceBatch {
    instances: Vec<Instance>,
}

impl InstanceBatch {
    pub fn generate(count: usize) -> Result<Self> {
        if count == 0 { return Err(KeystoneError::invalid("instance count must be positive")); }
        let mut instances = Vec::with_capacity(count);
        for index in 0..count {
            let value = index as f64;
            let position = Vec3::new(
                ((index % 100) as f64 - 50.0) * 1.5,
                0.0,
                ((index / 100) as f64 - (count as f64 / 200.0)) * 1.5,
            );
            let scale = 0.5 + (value * 0.6180339887).fract() * 0.5;
            instances.push(Instance { id: index as u32, position, scale });
        }
        Ok(Self { instances })
    }

    pub fn len(&self) -> usize { self.instances.len() }
    pub fn is_empty(&self) -> bool { self.instances.is_empty() }
    pub fn instances(&self) -> &[Instance] { &self.instances }

    /// Assign a coarse/fine detail level to every instance from camera distance.
    pub fn select_lods(&self, camera: Vec3, fine_distance: f64) -> LodPlan {
        let mut fine = Vec::new();
        let mut coarse = Vec::new();
        for instance in &self.instances {
            if (instance.position - camera).length() <= fine_distance { fine.push(instance.id); }
            else { coarse.push(instance.id); }
        }
        LodPlan { fine, coarse, total: self.instances.len() }
    }

    /// Pack one model matrix per instance (column-major f32, 64 bytes each).
    pub fn pack_models(&self, plan: &LodPlan) -> Vec<f32> {
        let mut models = Vec::with_capacity(plan.total * 16);
        for index in 0..plan.total {
            let instance = &self.instances[index];
            let model = Mat4::translation(
                instance.position.x, instance.position.y, instance.position.z,
            ) * Mat4::scale(instance.scale, instance.scale, instance.scale);
            for value in model.m.iter() { models.push(*value as f32); }
        }
        models
    }

    /// Pack model matrices for the given instance ids only (culled draw).
    pub fn pack_visible(&self, ids: &[u32]) -> Vec<f32> {
        let mut models = Vec::with_capacity(ids.len() * 16);
        for &id in ids {
            let index = id as usize;
            if index >= self.instances.len() { continue; }
            let instance = &self.instances[index];
            let model = Mat4::translation(
                instance.position.x, instance.position.y, instance.position.z,
            ) * Mat4::scale(instance.scale, instance.scale, instance.scale);
            for value in model.m.iter() { models.push(*value as f32); }
        }
        models
    }

    /// Return the ids of instances inside a view frustum.
    pub fn cull_frustum(&self, frustum: &Frustum) -> Vec<u32> {
        self.instances.iter().filter_map(|instance| {
            let radius = instance.scale * 0.866; // half diagonal of a unit cube
            frustum.contains_sphere(instance.position, radius).then_some(instance.id)
        }).collect()
    }

    /// Measure selection throughput (instances/sec) over `repeats` passes.
    pub fn selection_throughput(&self, camera: Vec3, repeats: u32) -> f64 {
        let started = Instant::now();
        for _ in 0..repeats { let _ = self.select_lods(camera, 30.0); }
        let seconds = started.elapsed().as_secs_f64();
        if seconds <= 0.0 { return 0.0; }
        self.instances.len() as f64 * repeats as f64 / seconds
    }
}

/// Filter packed 16-float column-major model matrices to those whose bounding
/// sphere intersects the view frustum. Pure functional core: no I/O, no GPU;
/// the renderer shell decides when to call it and uploads only the result.
pub fn cull_models_frustum(models: &[f32], frustum: Frustum) -> Vec<f32> {
    let mut visible = Vec::with_capacity(models.len());
    for matrix in models.chunks_exact(16) {
        let center = Vec3::new(matrix[12] as f64, matrix[13] as f64, matrix[14] as f64);
        let scale = matrix[0].abs().max(matrix[5].abs()).max(matrix[10].abs()) as f64;
        let radius = scale * 0.866; // half diagonal of a unit cube
        if frustum.contains_sphere(center, radius) {
            visible.extend_from_slice(matrix);
        }
    }
    visible
}


/// Minimum field size worth the fixed setup cost of culling.
const CULL_MIN_INSTANCES: usize = 1_000;

/// `pixels * expected_culled_fraction` above which saved GPU work exceeds the
/// pure-Rust plane tests. Calibrated from the 2026-11-22 A/B run: 320x240 with
/// ~0.5 culled (~38.8k) regressed (592 -> 338 FPS release), while 1080p with
/// the same fraction (~1.05M) is GPU-bound enough to benefit.
const CULL_PIXEL_WORK_THRESHOLD: f64 = 150_000.0;

/// Cheap pure decision: is it worth running the full frustum cull before draw?
///
/// Both the culling cost (six plane tests per instance) and the saved GPU work
/// (rasterising discarded instances) grow with the instance count, so the count
/// cancels out of the cost ratio; it is kept only as an absolute floor for tiny
/// fields. The discriminating term is `pixels * culled_fraction`.
pub fn should_cull(instance_count: usize, pixels: u64, visible_fraction_estimate: f64) -> bool {
    if instance_count < CULL_MIN_INSTANCES || pixels == 0 {
        return false;
    }
    let visible = visible_fraction_estimate.clamp(0.0, 1.0);
    let culled_fraction = 1.0 - visible;
    culled_fraction > 0.0 && pixels as f64 * culled_fraction > CULL_PIXEL_WORK_THRESHOLD
}

/// Deterministic O(`sample_limit`) estimate of the fraction of a packed model
/// stream inside `frustum`. Matrices are sampled at even strides; no GPU and no
/// allocation proportional to the field, so the decision itself stays cheap.
pub fn estimate_visible_fraction(models: &[f32], frustum: Frustum, sample_limit: usize) -> f64 {
    let count = models.len() / 16;
    if count == 0 || sample_limit == 0 {
        return 1.0; // assume the whole field is drawn -> caller skips culling
    }
    let stride = (count + sample_limit - 1) / sample_limit; // ceil, >= 1
    let mut visible = 0usize;
    let mut sampled = 0usize;
    let mut index = 0usize;
    while index < count {
        let matrix = &models[index * 16..index * 16 + 16];
        let center = Vec3::new(matrix[12] as f64, matrix[13] as f64, matrix[14] as f64);
        let scale = matrix[0].abs().max(matrix[5].abs()).max(matrix[10].abs()) as f64;
        if frustum.contains_sphere(center, scale * 0.866) {
            visible += 1;
        }
        sampled += 1;
        index += stride;
    }
    visible as f64 / sampled as f64
}

/// Six extracted view-frustum planes `(a, b, c, d)`; inside means `a*x+b*y+c*z+d >= 0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frustum {
    planes: [(f64, f64, f64, f64); 6],
    /// Precomputed plane normal lengths: a sphere test then costs no `sqrt`.
    lengths: [f64; 6],
}

impl Frustum {
    pub fn from_view_projection(matrix: &Mat4) -> Self {
        let m = &matrix.m;
        let row = |index: usize| (m[index], m[index + 4], m[index + 8], m[index + 12]);
        let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
        let add = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| -> (f64, f64, f64, f64) {
            (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3)
        };
        let sub = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| -> (f64, f64, f64, f64) {
            (a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3)
        };
        let planes = [
            add(r3, r0), sub(r3, r0), add(r3, r1),
            sub(r3, r1), add(r3, r2), sub(r3, r2),
        ];
        let length = |plane: (f64, f64, f64, f64)| -> f64 {
            (plane.0 * plane.0 + plane.1 * plane.1 + plane.2 * plane.2).sqrt()
        };
        Self {
            lengths: [
                length(planes[0]), length(planes[1]), length(planes[2]),
                length(planes[3]), length(planes[4]), length(planes[5]),
            ],
            planes,
        }
    }

    pub fn from_camera(camera: &crate::camera::PerspectiveCamera, aspect: f64) -> Result<Self> {
        let view = Mat4::look_at(
            camera.position,
            camera.position + camera.forward(),
            crate::math3d::Vec3::UP,
        )?;
        let projection = Mat4::perspective(camera.fov_y, aspect, camera.near, camera.far)?;
        Ok(Self::from_view_projection(&(projection * view)))
    }

    pub fn contains_sphere(&self, center: Vec3, radius: f64) -> bool {
        self.planes.iter().zip(self.lengths.iter()).all(
            |(&(a, b, c, d), &length)| {
                let distance = a * center.x + b * center.y + c * center.z + d;
                distance >= -radius * length
            },
        )
    }
}

/// Result of assigning detail levels.
#[derive(Debug, Clone, PartialEq)]
pub struct LodPlan {
    pub fine: Vec<u32>,
    pub coarse: Vec<u32>,
    pub total: usize,
}

impl LodPlan {
    pub fn fine_count(&self) -> usize { self.fine.len() }
    pub fn coarse_count(&self) -> usize { self.coarse.len() }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "total": self.total,
            "fine": self.fine_count(), "coarse": self.coarse_count(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hundred_k_instances_select_deterministically() {
        let batch = InstanceBatch::generate(100_000).unwrap();
        assert_eq!(batch.len(), 100_000);
        let camera = Vec3::new(0.0, 5.0, 40.0);
        let first = batch.select_lods(camera, 30.0);
        let second = batch.select_lods(camera, 30.0);
        assert_eq!(first, second);
        assert_eq!(first.fine_count() + first.coarse_count(), 100_000);
        assert!(first.fine_count() > 0 && first.coarse_count() > 0);
        assert_eq!(batch.pack_models(&first).len(), 100_000 * 16);
        assert!(batch.selection_throughput(camera, 2) > 0.0);
    }

    #[test]
    fn frustum_culling_reduces_instances() {
        let batch = InstanceBatch::generate(10_000).unwrap();
        let camera = crate::camera::PerspectiveCamera::new(
            Vec3::new(0.0, 5.0, 40.0), 0.0, 0.0);
        let frustum = Frustum::from_camera(&camera, 4.0 / 3.0).unwrap();
        let visible = batch.cull_frustum(&frustum);
        assert!(!visible.is_empty());
        assert!(visible.len() < batch.len(), "culling must discard off-screen instances");
        let models = batch.pack_visible(&visible);
        assert_eq!(models.len(), visible.len() * 16);

        let identity = Mat4::identity();
        let center = Frustum::from_view_projection(&identity);
        assert!(center.contains_sphere(Vec3::ZERO, 0.0));
    }
}
