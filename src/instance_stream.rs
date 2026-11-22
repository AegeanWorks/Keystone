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

    /// Measure selection throughput (instances/sec) over `repeats` passes.
    pub fn selection_throughput(&self, camera: Vec3, repeats: u32) -> f64 {
        let started = Instant::now();
        for _ in 0..repeats { let _ = self.select_lods(camera, 30.0); }
        let seconds = started.elapsed().as_secs_f64();
        if seconds <= 0.0 { return 0.0; }
        self.instances.len() as f64 * repeats as f64 / seconds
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
}
