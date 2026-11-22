//! Skinned mesh upload helper (port of `keystone/gpu/skinned_buffer.py`).

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;

/// A skinned mesh upload: base stream plus padded joint/weight attributes.
#[derive(Debug, Clone)]
pub struct SkinnedGpuMesh {
    pub mesh: MeshData,
    pub vertices: Vec<f32>,
}

impl SkinnedGpuMesh {
    pub fn new(mesh: MeshData) -> Result<Self> {
        if !mesh.skinned() { return Err(KeystoneError::invalid("skinned buffer needs a skinned mesh")); }
        Ok(Self { vertices: mesh.interleaved_skinned()?.into_iter().map(|v| v as f32).collect(), mesh })
    }

    pub fn stride_floats(&self) -> usize { 11 + 8 }
    pub fn vertex_count(&self) -> usize { self.mesh.vertex_count() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Mat4;
    use crate::primitives;

    #[test]
    fn builds_skinned_stream() {
        let mut mesh = primitives::cube_default();
        mesh.joints = vec![vec![0]; mesh.vertex_count()];
        mesh.weights = vec![vec![1.0]; mesh.vertex_count()];
        mesh.skin_joints = vec!["root".to_string()];
        mesh.skin_inverse_bind = vec![Mat4::identity().flat()];
        let gpu = SkinnedGpuMesh::new(mesh).unwrap();
        assert_eq!(gpu.vertices.len(), gpu.vertex_count() * gpu.stride_floats());
        assert!(SkinnedGpuMesh::new(primitives::cube_default()).is_err());
    }
}
