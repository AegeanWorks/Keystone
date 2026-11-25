//! Indexed triangle mesh data and surface materials (port of `keystone.geometry`).

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;

pub const MAX_SKIN_INFLUENCES: usize = 4;
pub const MAX_SKIN_BONES: usize = 64;

/// Blinn-Phong surface parameters with PBR extensions used by the renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    pub color: Vec3,
    pub specular: f64,
    pub shininess: f64,
    pub checker_scale: f64,
    pub metallic: f64,
    pub roughness: f64,
    pub emissive: Vec3,
    pub opacity: f64,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: Vec3::new(0.78, 0.78, 0.82), specular: 0.35, shininess: 32.0,
            checker_scale: 0.0, metallic: 0.0, roughness: 0.7, emissive: Vec3::ZERO,
            opacity: 1.0,
        }
    }
}

impl Material {
    pub fn new(
        color: Vec3, specular: f64, shininess: f64, checker_scale: f64,
        metallic: f64, roughness: f64, emissive: Vec3,
    ) -> Result<Self> {
        color.require_finite("material color")?;
        emissive.require_finite("material emissive")?;
        if specular < 0.0 { return Err(KeystoneError::invalid("specular must be non-negative")); }
        if shininess <= 0.0 { return Err(KeystoneError::invalid("shininess must be positive")); }
        if checker_scale < 0.0 { return Err(KeystoneError::invalid("checker_scale must be non-negative")); }
        if !(0.0..=1.0).contains(&metallic) { return Err(KeystoneError::invalid("metallic must be within [0, 1]")); }
        if !(0.0..=1.0).contains(&roughness) { return Err(KeystoneError::invalid("roughness must be within [0, 1]")); }
        Ok(Self { color, specular, shininess, checker_scale, metallic, roughness, emissive, opacity: 1.0 })
    }

    /// Set validated surface opacity, where 0 is invisible and 1 is opaque.
    pub fn with_opacity(mut self, opacity: f64) -> Result<Self> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(KeystoneError::invalid("material opacity must be finite and within [0, 1]"));
        }
        self.opacity = opacity;
        Ok(self)
    }
}

/// An immutable indexed triangle mesh with optional UVs, colors and skinning.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshData {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f64; 2]>,
    pub indices: Vec<usize>,
    pub colors: Vec<Vec3>,
    pub joints: Vec<Vec<u32>>,
    pub weights: Vec<Vec<f64>>,
    pub skin_joints: Vec<String>,
    pub skin_inverse_bind: Vec<[f64; 16]>,
}

impl Default for MeshData {
    fn default() -> Self {
        Self {
            positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(),
            indices: Vec::new(), colors: Vec::new(), joints: Vec::new(),
            weights: Vec::new(), skin_joints: Vec::new(), skin_inverse_bind: Vec::new(),
        }
    }
}

impl MeshData {
    /// Full geometry serialization for lossless scene round-trips.
    ///
    /// The structural `Node::to_json` only records vertex/triangle counts; this
    /// payload keeps every attribute so a saved scene can be reloaded and
    /// rendered identically.
    pub fn to_full_json(&self) -> serde_json::Value {
        serde_json::json!({
            "positions": self.positions.iter().map(|value| value.as_array()).collect::<Vec<_>>(),
            "normals": self.normals.iter().map(|value| value.as_array()).collect::<Vec<_>>(),
            "uvs": self.uvs,
            "indices": self.indices,
            "colors": self.colors.iter().map(|value| value.as_array()).collect::<Vec<_>>(),
            "joints": self.joints,
            "weights": self.weights,
            "skin_joints": self.skin_joints,
            "skin_inverse_bind": self.skin_inverse_bind,
        })
    }

    pub fn from_full_json(value: &serde_json::Value) -> Result<Self> {
        use serde_json::Value;
        let vectors = |key: &str| -> Result<Vec<Vec3>> {
            value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid(format!("mesh {key} must be an array")))?
                .iter().map(|entry| {
                    let parts = entry.as_array()
                        .ok_or_else(|| KeystoneError::invalid("mesh vector needs three numbers"))?;
                    if parts.len() != 3 { return Err(KeystoneError::invalid("mesh vector needs three numbers")); }
                    Ok(Vec3::new(
                        parts[0].as_f64().ok_or_else(|| KeystoneError::invalid("mesh vector needs finite numbers"))?,
                        parts[1].as_f64().ok_or_else(|| KeystoneError::invalid("mesh vector needs finite numbers"))?,
                        parts[2].as_f64().ok_or_else(|| KeystoneError::invalid("mesh vector needs finite numbers"))?,
                    ))
                }).collect()
        };
        let numbers = |key: &str| -> Result<Vec<usize>> {
            value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid(format!("mesh {key} must be an array")))?
                .iter().map(|entry| entry.as_u64()
                    .map(|number| number as usize)
                    .ok_or_else(|| KeystoneError::invalid(format!("mesh {key} needs non-negative integers"))))
                .collect()
        };
        let matrix_list = |key: &str| -> Result<Vec<[f64; 16]>> {
            value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid(format!("mesh {key} must be an array")))?
                .iter().map(|entry| {
                    let parts = entry.as_array()
                        .ok_or_else(|| KeystoneError::invalid("matrix needs 16 numbers"))?;
                    if parts.len() != 16 { return Err(KeystoneError::invalid("matrix needs 16 numbers")); }
                    let mut matrix = [0.0; 16];
                    for (index, item) in parts.iter().enumerate() {
                        matrix[index] = item.as_f64()
                            .ok_or_else(|| KeystoneError::invalid("matrix needs finite numbers"))?;
                    }
                    Ok(matrix)
                }).collect()
        };
        let uvs = value.get("uvs").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("mesh uvs must be an array"))?
            .iter().map(|entry| {
                let parts = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("each uv must be a pair"))?;
                if parts.len() != 2 { return Err(KeystoneError::invalid("each uv must be a pair")); }
                Ok([
                    parts[0].as_f64().ok_or_else(|| KeystoneError::invalid("uv needs numbers"))?,
                    parts[1].as_f64().ok_or_else(|| KeystoneError::invalid("uv needs numbers"))?,
                ])
            }).collect::<Result<Vec<[f64; 2]>>>()?;
        let joint_values = value.get("joints").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("mesh joints must be an array"))?
            .iter().map(|entry| entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("mesh joints need integer arrays"))
                .and_then(|parts| parts.iter().map(|item| item.as_u64()
                    .map(|number| number as u32)
                    .ok_or_else(|| KeystoneError::invalid("mesh joints need integers"))).collect()))
            .collect::<Result<Vec<Vec<u32>>>>()?;
        let weight_values = value.get("weights").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("mesh weights must be an array"))?
            .iter().map(|entry| entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("mesh weights need number arrays"))
                .and_then(|parts| parts.iter().map(|item| item.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("mesh weights need numbers"))).collect()))
            .collect::<Result<Vec<Vec<f64>>>>()?;
        let skin_names = value.get("skin_joints").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("mesh skin_joints must be an array"))?
            .iter().map(|entry| entry.as_str()
                .map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid("mesh skin_joints need strings")))
            .collect::<Result<Vec<String>>>()?;
        Self::new(
            vectors("positions")?, vectors("normals")?, uvs, numbers("indices")?,
            vectors("colors")?, joint_values, weight_values, skin_names,
            matrix_list("skin_inverse_bind")?,
        )
    }

    /// Build and validate a mesh. `positions` and `normals` must have equal,
    /// non-zero length; indices must describe complete in-range triangles.
    pub fn new(
        positions: Vec<Vec3>, normals: Vec<Vec3>, uvs: Vec<[f64; 2]>, indices: Vec<usize>,
        colors: Vec<Vec3>, joints: Vec<Vec<u32>>, weights: Vec<Vec<f64>>,
        skin_joints: Vec<String>, skin_inverse_bind: Vec<[f64; 16]>,
    ) -> Result<Self> {
        let count = positions.len();
        if count < 3 { return Err(KeystoneError::invalid("a mesh needs at least three vertices")); }
        for position in &positions { position.require_finite("positions")?; }
        for normal in &normals { normal.require_finite("normals")?; }
        if normals.len() != count { return Err(KeystoneError::invalid("every vertex needs exactly one normal")); }
        if !uvs.is_empty() && uvs.len() != count {
            return Err(KeystoneError::invalid("UVs, when present, must match the vertex count"));
        }
        if uvs.iter().any(|uv| !uv[0].is_finite() || !uv[1].is_finite()) {
            return Err(KeystoneError::invalid("UVs must hold 2 finite numbers"));
        }
        if !colors.is_empty() && colors.len() != count {
            return Err(KeystoneError::invalid("vertex colors, when present, must match the vertex count"));
        }
        for color in &colors { color.require_finite("vertex colors")?; }
        if indices.is_empty() || indices.len() % 3 != 0 {
            return Err(KeystoneError::invalid("indices must contain complete triangles"));
        }
        if indices.iter().any(|index| *index >= count) {
            return Err(KeystoneError::invalid("an index points outside the vertex array"));
        }
        if !joints.is_empty() || !weights.is_empty() {
            if joints.is_empty() || weights.is_empty() {
                return Err(KeystoneError::invalid("skin joints and weights must appear together"));
            }
            if joints.len() != count || weights.len() != count {
                return Err(KeystoneError::invalid("skin joints and weights must match the vertex count"));
            }
            for (vertex_joints, vertex_weights) in joints.iter().zip(weights.iter()) {
                if vertex_joints.is_empty() || vertex_joints.len() > MAX_SKIN_INFLUENCES {
                    return Err(KeystoneError::invalid("each vertex needs 1 to 4 joint influences"));
                }
                if vertex_joints.len() != vertex_weights.len() {
                    return Err(KeystoneError::invalid("joint and weight counts must match per vertex"));
                }
                if vertex_weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
                    return Err(KeystoneError::invalid("skin weights must be finite and non-negative"));
                }
                if (vertex_weights.iter().sum::<f64>() - 1.0).abs() > 1e-3 {
                    return Err(KeystoneError::invalid("skin weights must sum to 1"));
                }
            }
        }
        if !skin_joints.is_empty() || !skin_inverse_bind.is_empty() {
            if joints.is_empty() || weights.is_empty() || skin_joints.is_empty() || skin_inverse_bind.is_empty() {
                return Err(KeystoneError::invalid("a skin palette needs joints, weights, names and inverse bind matrices"));
            }
            if skin_joints.is_empty() || skin_joints.len() > MAX_SKIN_BONES {
                return Err(KeystoneError::invalid("skin joint names must number 1 to 64"));
            }
            if skin_joints.iter().any(|name| name.trim().is_empty()) {
                return Err(KeystoneError::invalid("skin joint names must be non-blank strings"));
            }
            let mut unique = skin_joints.clone();
            unique.sort();
            unique.dedup();
            if unique.len() != skin_joints.len() {
                return Err(KeystoneError::invalid("skin joint names must be unique"));
            }
            if skin_inverse_bind.len() != skin_joints.len() {
                return Err(KeystoneError::invalid("inverse bind matrices must match the joint count"));
            }
            if skin_inverse_bind.iter().any(|m| m.iter().any(|value| !value.is_finite())) {
                return Err(KeystoneError::invalid("inverse bind matrices must hold 16 finite numbers"));
            }
            if joints.iter().flatten().any(|joint| *joint as usize >= skin_joints.len()) {
                return Err(KeystoneError::invalid("skin joint index is out of range"));
            }
        }
        Ok(Self {
            positions, normals, uvs, indices, colors, joints, weights,
            skin_joints, skin_inverse_bind,
        })
    }

    /// Build a simple, unskinned mesh from positions, normals, UVs and indices.
    pub fn simple(positions: Vec<Vec3>, normals: Vec<Vec3>, uvs: Vec<[f64; 2]>, indices: Vec<usize>) -> Result<Self> {
        Self::new(positions, normals, uvs, indices, Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new())
    }

    pub fn skinned(&self) -> bool {
        !self.joints.is_empty() && !self.weights.is_empty()
            && !self.skin_joints.is_empty() && !self.skin_inverse_bind.is_empty()
    }

    pub fn vertex_count(&self) -> usize { self.positions.len() }
    pub fn triangle_count(&self) -> usize { self.indices.len() / 3 }

    pub fn bounds(&self) -> Result<(Vec3, Vec3)> {
        let first = self.positions[0];
        let mut low = first;
        let mut high = first;
        for point in &self.positions {
            low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
            high = Vec3::new(high.x.max(point.x), high.y.max(point.y), high.z.max(point.z));
        }
        Ok((low, high))
    }

    /// Pack position, normal, UV and color into one GPU vertex stream.
    pub fn interleaved(&self) -> Vec<f64> {
        let mut stream = Vec::with_capacity(self.positions.len() * 11);
        for index in 0..self.positions.len() {
            let position = self.positions[index];
            let normal = self.normals[index];
            let uv = self.uvs.get(index).copied().unwrap_or([0.0, 0.0]);
            let color = self.colors.get(index).copied().unwrap_or(Vec3::ONE);
            stream.extend_from_slice(&position.as_array());
            stream.extend_from_slice(&normal.as_array());
            stream.extend_from_slice(&uv);
            stream.extend_from_slice(&color.as_array());
        }
        stream
    }

    /// Pack the base stream plus padded joints and weights for the GPU.
    pub fn interleaved_skinned(&self) -> Result<Vec<f64>> {
        if !self.skinned() { return Err(KeystoneError::invalid("mesh has no skinning influences")); }
        let mut stream = self.interleaved();
        for index in 0..self.positions.len() {
            let joints = &self.joints[index];
            let weights = &self.weights[index];
            for slot in 0..MAX_SKIN_INFLUENCES {
                stream.push(joints.get(slot).copied().unwrap_or(0) as f64);
            }
            for slot in 0..MAX_SKIN_INFLUENCES {
                stream.push(weights.get(slot).copied().unwrap_or(0.0));
            }
        }
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_validation_and_interleaving() {
        let positions = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)];
        let normals = vec![Vec3::UP; 3];
        let mesh = MeshData::simple(positions, normals, vec![[0.0, 0.0]; 3], vec![0, 1, 2]).unwrap();
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.interleaved().len(), 33);
        assert!(mesh.interleaved_skinned().is_err());
        assert!(MeshData::simple(vec![Vec3::ZERO], vec![Vec3::UP], vec![], vec![0]).is_err());
        assert!(MeshData::simple(
            vec![Vec3::ZERO, Vec3::RIGHT, Vec3::UP], vec![Vec3::UP; 3], vec![], vec![0, 1, 5]
        ).is_err());
    }

    #[test]
    fn material_validation() {
        assert!(Material::default().checker_scale >= 0.0);
        let bad = Material::new(Vec3::ZERO, -1.0, 32.0, 0.0, 0.0, 0.5, Vec3::ZERO);
        assert!(bad.is_err());
    }
}
