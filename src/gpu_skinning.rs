//! GPU skinning support: bone-palette packing and the skinned vertex layout.
//!
//! Pure-Rust and default-feature safe, so the CPU reference can validate the
//! exact buffer layout the WGSL vertex stage consumes.

use crate::error::{KeystoneError, Result};
use crate::geometry::{MeshData, MAX_SKIN_BONES, MAX_SKIN_INFLUENCES};
use crate::math3d::{Mat4, Vec3};
use crate::scene::Scene;

/// One vertex attribute in the skinned stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexAttribute {
    pub offset_floats: usize,
    pub shader_location: u32,
    pub format: &'static str,
}

/// Layout of `MeshData::interleaved_skinned`: 11 base floats plus four joint
/// indices and four weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinnedVertexLayout {
    pub stride_floats: usize,
    pub joints: VertexAttribute,
    pub weights: VertexAttribute,
}

pub fn skinned_vertex_layout() -> SkinnedVertexLayout {
    SkinnedVertexLayout {
        stride_floats: 11 + MAX_SKIN_INFLUENCES * 2,
        joints: VertexAttribute {
            offset_floats: 11, shader_location: 2, format: "Uint32x4",
        },
        weights: VertexAttribute {
            offset_floats: 11 + MAX_SKIN_INFLUENCES, shader_location: 3, format: "Float32x4",
        },
    }
}

/// A bone palette of up to [`MAX_SKIN_BONES`] matrices.
#[derive(Debug, Clone, PartialEq)]
pub struct BonePalette {
    bones: Vec<Mat4>,
}

impl BonePalette {
    pub fn new(bones: Vec<Mat4>) -> Result<Self> {
        if bones.is_empty() { return Err(KeystoneError::invalid("bone palette must not be empty")); }
        if bones.len() > MAX_SKIN_BONES {
            return Err(KeystoneError::invalid(format!(
                "bone palette has {} entries, maximum is {MAX_SKIN_BONES}", bones.len()
            )));
        }
        Ok(Self { bones })
    }

    pub fn len(&self) -> usize { self.bones.len() }
    pub fn is_empty(&self) -> bool { self.bones.is_empty() }
    pub fn bones(&self) -> &[Mat4] { &self.bones }

    /// Pack into a fixed 64-matrix array (1024 floats / 4096 bytes).
    pub fn pack(&self) -> [f32; MAX_SKIN_BONES * 16] {
        let mut packed = [0f32; MAX_SKIN_BONES * 16];
        for (index, bone) in self.bones.iter().enumerate() {
            for (slot, value) in bone.m.iter().enumerate() {
                packed[index * 16 + slot] = *value as f32;
            }
        }
        packed
    }

    /// CPU reference deform using this palette (mirrors the WGSL vertex stage).
    pub fn deform(
        &self, position: Vec3, normal: Vec3, joints: &[u32], weights: &[f64],
    ) -> Result<(Vec3, Vec3)> {
        crate::skin::skin_point(position, normal, joints, weights, &self.bones)
    }
}

/// Resolve a scene's joint nodes into a packed bone palette for a mesh.
pub fn bone_palette(scene: &Scene, mesh: &MeshData) -> Result<BonePalette> {
    BonePalette::new(crate::skin::bone_matrices(scene, mesh)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_packs_and_validates() {
        let palette = BonePalette::new(vec![Mat4::identity()]).unwrap();
        let packed = palette.pack();
        assert_eq!(packed.len(), MAX_SKIN_BONES * 16);
        assert_eq!(packed[0], 1.0);
        assert_eq!(packed[5], 1.0);
        assert_eq!(packed[10], 1.0);
        assert_eq!(packed[15], 1.0);
        assert!(BonePalette::new(vec![]).is_err());
        assert!(BonePalette::new(vec![Mat4::identity(); MAX_SKIN_BONES + 1]).is_err());
        assert_eq!(skinned_vertex_layout().stride_floats, 19);
    }
}
