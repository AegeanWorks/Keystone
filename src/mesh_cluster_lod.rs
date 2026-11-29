//! Deterministic GPU-driven mesh cluster LOD state.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// One mesh cluster with a screen-error budget.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshCluster {
    pub id: u32,
    pub center: Vec3,
    pub radius: f64,
    pub triangles: usize,
    pub error: f64,
}

impl MeshCluster {
    pub fn new(
        id: u32, center: Vec3, radius: f64, triangles: usize, error: f64,
    ) -> Result<Self> {
        center.require_finite("cluster center")?;
        if !radius.is_finite() || radius <= 0.0 || triangles == 0
            || !error.is_finite() || error <= 0.0 {
            return Err(KeystoneError::invalid("mesh cluster settings are invalid"));
        }
        Ok(Self { id, center, radius, triangles, error })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "center": self.center.as_array(), "radius": self.radius,
            "triangles": self.triangles, "error": self.error})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let center = value.get("center").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("cluster center is required"))?;
        if center.len() != 3 { return Err(KeystoneError::invalid("cluster center needs three axes")); }
        let number = |index: usize| center[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("cluster center must be numeric"));
        Self::new(
            value.get("id").and_then(Value::as_u64).unwrap_or(0) as u32,
            Vec3::new(number(0)?, number(1)?, number(2)?),
            value.get("radius").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cluster radius is required"))?,
            value.get("triangles").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("error").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("cluster error is required"))?,
        )
    }
}

/// Serializable group of mesh clusters.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterLodGroup {
    pub id: String,
    pub clusters: Vec<MeshCluster>,
}

impl ClusterLodGroup {
    pub fn new(id: &str, clusters: Vec<MeshCluster>) -> Result<Self> {
        if id.trim().is_empty() || clusters.is_empty() {
            return Err(KeystoneError::invalid("cluster group needs an id and clusters"));
        }
        Ok(Self { id: id.to_string(), clusters })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id,
            "clusters": self.clusters.iter().map(|cluster| cluster.to_json()).collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let clusters = value.get("clusters").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("cluster list is required"))?
            .iter().map(MeshCluster::from_json).collect::<Result<Vec<_>>>()?;
        Self::new(value.get("id").and_then(Value::as_str).unwrap_or(""), clusters)
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "clusters": self.clusters.len()})
    }
}

/// Fixed-step cluster LOD state mirrored by the GPU compute pass.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshClusterRuntime {
    clusters: Vec<MeshCluster>,
    levels: Vec<u32>,
    camera: Vec3,
    tick: u64,
}

impl MeshClusterRuntime {
    pub fn new(clusters: Vec<MeshCluster>) -> Result<Self> {
        if clusters.is_empty() {
            return Err(KeystoneError::invalid("cluster runtime needs clusters"));
        }
        let count = clusters.len();
        Ok(Self { clusters, levels: vec![0; count], camera: Vec3::ZERO, tick: 0 })
    }

    pub fn clusters(&self) -> &[MeshCluster] { &self.clusters }
    pub fn camera(&self) -> Vec3 { self.camera }
    pub fn levels(&self) -> &[u32] { &self.levels }

    pub fn step(&mut self, camera: Vec3, dt: f64) -> Result<Value> {
        camera.require_finite("cluster camera")?;
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("cluster step must be positive and finite"));
        }
        self.camera = camera;
        for (index, cluster) in self.clusters.iter().enumerate() {
            let distance = (cluster.center - camera).length().max(0.0);
            let ratio = (distance / cluster.radius).max(1.0);
            self.levels[index] = (ratio.log2().floor().max(0.0) as u32).min(3);
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1,
            "group": ClusterLodGroup::new("runtime", self.clusters.clone()).unwrap().to_json(),
            "levels": self.levels, "camera": self.camera.as_array(), "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let group = ClusterLodGroup::from_json(
            value.get("group").ok_or_else(|| KeystoneError::invalid("cluster group required"))?)?;
        let mut runtime = Self::new(group.clusters)?;
        if let Some(levels) = value.get("levels").and_then(Value::as_array) {
            if levels.len() != runtime.levels.len() {
                return Err(KeystoneError::invalid("cluster level array has wrong size"));
            }
            for (index, entry) in levels.iter().enumerate() {
                runtime.levels[index] = entry.as_u64().unwrap_or(0) as u32;
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "clusters": self.clusters.len(),
            "levels": self.levels, "visible": self.levels.iter().filter(|level| **level < 3).count()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = MeshClusterRuntime::new(vec![MeshCluster::new(
            1, Vec3::ZERO, 1.0, 10, 0.01).unwrap()]).unwrap();
        assert!(runtime.step(Vec3::ZERO, 0.0).is_err());
    }

    #[test]
    fn group_rejects_empty_clusters() {
        assert!(ClusterLodGroup::new("a", vec![]).is_err());
    }
}
