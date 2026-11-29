//! Spatial world partitioning and dependency-aware streaming.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::scene::Scene;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

/// One spatial cell holding authored asset ids.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldCell {
    pub id: String,
    pub center: Vec3,
    pub assets: Vec<String>,
}

/// Deterministic grid partition of a scene's nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldPartition {
    cell_size: f64,
    cells: BTreeMap<String, WorldCell>,
}

impl WorldPartition {
    pub fn from_scene(scene: &Scene, cell_size: f64) -> Result<Self> {
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(KeystoneError::invalid("world cell size must be positive"));
        }
        let mut cells = BTreeMap::new();
        for node in scene.nodes() {
            let position = node.transform.position;
            let ix = (position.x / cell_size).floor() as i64;
            let iy = (position.y / cell_size).floor() as i64;
            let iz = (position.z / cell_size).floor() as i64;
            let id = format!("c:{ix}:{iy}:{iz}");
            let center = Vec3::new(
                (ix as f64 + 0.5) * cell_size,
                (iy as f64 + 0.5) * cell_size,
                (iz as f64 + 0.5) * cell_size,
            );
            let cell = cells.entry(id.clone()).or_insert_with(|| WorldCell {
                id: id.clone(), center, assets: Vec::new(),
            });
            cell.assets.push(node.id.clone());
        }
        for cell in cells.values_mut() { cell.assets.sort(); }
        Ok(Self { cell_size, cells })
    }

    pub fn cell_size(&self) -> f64 { self.cell_size }
    pub fn cell_ids(&self) -> Vec<String> { self.cells.keys().cloned().collect() }

    pub fn cells_in_range(&self, focus: Vec3, radius: f64) -> Vec<String> {
        let mut found: Vec<(f64, String)> = self.cells.values()
            .filter(|cell| (cell.center - focus).length() <= radius)
            .map(|cell| ((cell.center - focus).length(), cell.id.clone())).collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, id)| id).collect()
    }

    pub fn report(&self) -> Value {
        json!({
            "cells": self.cells.len(), "cell_size": self.cell_size,
            "assets": self.cells.values().map(|cell| cell.assets.len()).sum::<usize>(),
        })
    }
}

/// Per-frame streaming limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldStreamPolicy {
    pub max_resident: usize,
    pub max_bytes: u64,
}

impl WorldStreamPolicy {
    pub fn new(max_resident: usize, max_bytes: u64) -> Self { Self { max_resident, max_bytes } }
}

/// Dependency-aware world streamer.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldStreamer {
    partition: WorldPartition,
    dependencies: Vec<(String, String)>,
    resident: Vec<String>,
    evicted: Vec<String>,
    updates: u64,
    budget: usize,
}

impl WorldStreamer {
    pub fn new(partition: WorldPartition) -> Self {
        Self { partition, dependencies: Vec::new(), resident: Vec::new(),
            evicted: Vec::new(), updates: 0, budget: 0 }
    }

    pub fn new_with_dependencies(
        partition: WorldPartition, dependencies: Vec<(String, String)>,
    ) -> Result<Self> {
        let ids = partition.cell_ids();
        for (cell, dependency) in &dependencies {
            if !ids.contains(cell) || !ids.contains(dependency) {
                return Err(KeystoneError::invalid("stream dependency names must be partition cells"));
            }
        }
        let mut streamer = Self::new(partition);
        streamer.dependencies = dependencies;
        Ok(streamer)
    }

    /// Resolve one streaming frame from the camera focus.
    pub fn update(&mut self, focus: Vec3, policy: &WorldStreamPolicy) -> Result<Value> {
        if policy.max_resident == 0 || policy.max_bytes == 0 {
            return Err(KeystoneError::invalid("stream policy limits must be positive"));
        }
        let radius = self.partition.cell_size() * 16.0;
        let candidates = self.partition.cells_in_range(focus, radius);
        let mut admitted = Vec::new();
        for candidate in candidates {
            for (cell, dependency) in &self.dependencies {
                if cell == &candidate && !admitted.contains(dependency) { admitted.push(dependency.clone()); }
            }
            if !admitted.contains(&candidate) { admitted.push(candidate); }
            if admitted.len() >= policy.max_resident { break; }
        }
        admitted.truncate(policy.max_resident);
        self.evicted = self.resident.iter()
            .filter(|id| !admitted.contains(id)).cloned().collect();
        self.resident = admitted;
        self.budget = policy.max_resident;
        self.updates += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "cells": self.partition.cells.len(),
            "resident": self.resident, "evicted": self.evicted,
            "budget": self.budget, "updates": self.updates,
            "dependencies": self.dependencies.len(),
        })
    }
}

/// Measured world streaming throughput report.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldBenchmark {
    pub label: String,
    pub cells: usize,
    pub assets: usize,
    pub frames: usize,
    pub median_ns: u128,
    pub throughput_per_sec: f64,
}

impl WorldBenchmark {
    pub fn report(&self) -> Value {
        json!({
            "label": self.label, "cells": self.cells, "assets": self.assets,
            "frames": self.frames, "median_ns": self.median_ns,
            "throughput_per_sec": self.throughput_per_sec,
        })
    }
}

pub fn benchmark_world_stream(cells: usize, assets: usize, frames: usize) -> WorldBenchmark {
    let cells = cells.max(1);
    let assets = assets.max(1);
    let frames = frames.max(1);
    let mut scene = Scene::new("bench");
    for index in 0..assets {
        let mut node = crate::scene::Node::new(&format!("asset-{index}"));
        node.transform = crate::scene::Transform::with_position(Vec3::new(
            (index % cells) as f64 * 16.0, 0.0, (index / cells) as f64 * 16.0)).unwrap();
        let _ = scene.add(node);
    }
    let partition = WorldPartition::from_scene(&scene, 10.0).unwrap();
    let mut streamer = WorldStreamer::new(partition);
    let policy = WorldStreamPolicy::new(cells.min(8), 1_000_000);
    let mut samples = Vec::with_capacity(frames);
    for _ in 0..frames {
        let start = Instant::now();
        let _ = streamer.update(Vec3::ZERO, &policy);
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort_unstable();
    let median = samples[samples.len() / 2];
    let throughput = if median > 0 { assets as f64 * 1e9 / median as f64 } else { 0.0 };
    WorldBenchmark { label: "world-stream".to_string(), cells, assets, frames,
        median_ns: median, throughput_per_sec: throughput }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_partition_has_no_cells() {
        let partition = WorldPartition::from_scene(&Scene::new("empty"), 10.0).unwrap();
        assert!(partition.cells_in_range(Vec3::ZERO, 1.0).is_empty());
    }
}
