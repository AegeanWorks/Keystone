//! Compose quads and boxes into a single indexed mesh (port of `mesh_builder.py`).

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::math3d::{Mat4, Vec3};

type Point = [f64; 3];

/// Accumulates flat-shaded quads and boxes, then builds one mesh.
pub struct MeshBuilder {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<[f64; 2]>,
    colors: Vec<Vec3>,
    indices: Vec<usize>,
    joints: Vec<Vec<u32>>,
    weights: Vec<Vec<f64>>,
    skin_joints: Vec<String>,
    skin_inverse_bind: Vec<[f64; 16]>,
    mode: Option<&'static str>,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self {
            positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(),
            colors: Vec::new(), indices: Vec::new(), joints: Vec::new(),
            weights: Vec::new(), skin_joints: Vec::new(),
            skin_inverse_bind: Vec::new(), mode: None,
        }
    }
}

impl MeshBuilder {
    pub fn new() -> Self { Self::default() }

    fn require_mode(&mut self, mode: &'static str) -> Result<()> {
        match self.mode {
            None => self.mode = Some(mode),
            Some(current) if current != mode => {
                return Err(KeystoneError::invalid(format!(
                    "cannot mix {} and {mode} geometry in one builder", current
                )));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn add_quad(&mut self, p0: Point, p1: Point, p2: Point, p3: Point, color: Point) -> Result<&mut Self> {
        self.require_mode("plain")?;
        let (a, b, c) = (Vec3::from(p0), Vec3::from(p1), Vec3::from(p2));
        let normal = (b - a).cross(c - a).normalized();
        if normal.length_squared() < 1e-12 {
            return Err(KeystoneError::invalid("quad corners are collinear or degenerate"));
        }
        let base = self.positions.len();
        for (point, uv) in [
            (p0, [0.0, 1.0]), (p1, [1.0, 1.0]), (p2, [1.0, 0.0]), (p3, [0.0, 0.0]),
        ] {
            self.positions.push(Vec3::from(point));
            self.normals.push(normal);
            self.uvs.push(uv);
            self.colors.push(Vec3::from(color));
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        Ok(self)
    }

    pub fn add_box(&mut self, center: Point, size: Point, color: Point) -> Result<&mut Self> {
        let (cx, cy, cz) = (center[0], center[1], center[2]);
        let (sx, sy, sz) = (size[0], size[1], size[2]);
        if sx <= 0.0 || sy <= 0.0 || sz <= 0.0 {
            return Err(KeystoneError::invalid("box dimensions must be positive"));
        }
        let (x0, x1) = (cx - sx / 2.0, cx + sx / 2.0);
        let (y0, y1) = (cy - sy / 2.0, cy + sy / 2.0);
        let (z0, z1) = (cz - sz / 2.0, cz + sz / 2.0);
        let faces: [[Point; 4]; 6] = [
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        ];
        for face in faces {
            self.add_quad(face[0], face[1], face[2], face[3], color)?;
        }
        Ok(self)
    }

    /// Merge another mesh under a uniform scale and translation.
    pub fn add_mesh(&mut self, mesh: &MeshData, offset: Point, scale: f64, color: Point) -> Result<&mut Self> {
        self.require_mode("plain")?;
        if scale <= 0.0 { return Err(KeystoneError::invalid("mesh scale must be positive")); }
        let base = self.positions.len();
        for index in 0..mesh.positions.len() {
            let position = mesh.positions[index];
            self.positions.push(Vec3::new(
                position.x * scale + offset[0],
                position.y * scale + offset[1],
                position.z * scale + offset[2],
            ));
            self.normals.push(mesh.normals[index]);
            self.uvs.push(mesh.uvs.get(index).copied().unwrap_or([0.0, 0.0]));
            let source = mesh.colors.get(index).copied().unwrap_or(Vec3::ONE);
            self.colors.push(Vec3::new(
                source.x * color[0], source.y * color[1], source.z * color[2],
            ));
        }
        self.indices.extend(mesh.indices.iter().map(|index| base + *index));
        Ok(self)
    }

    /// Merge a mesh transformed by a world matrix (positions and normals).
    pub fn add_mesh_matrix(&mut self, mesh: &MeshData, matrix: Mat4, color: Point) -> Result<&mut Self> {
        self.require_mode("plain")?;
        let inverse = matrix.inverse()?;
        let base = self.positions.len();
        for index in 0..mesh.positions.len() {
            let point = matrix.transform_point(mesh.positions[index])?;
            let raw = mesh.normals[index];
            let m = inverse.m;
            let normal = Vec3::new(
                m[0] * raw.x + m[1] * raw.y + m[2] * raw.z,
                m[4] * raw.x + m[5] * raw.y + m[6] * raw.z,
                m[8] * raw.x + m[9] * raw.y + m[10] * raw.z,
            ).normalized();
            self.positions.push(point);
            self.normals.push(normal);
            self.uvs.push(mesh.uvs.get(index).copied().unwrap_or([0.0, 0.0]));
            let source = mesh.colors.get(index).copied().unwrap_or(Vec3::ONE);
            self.colors.push(Vec3::new(
                source.x * color[0], source.y * color[1], source.z * color[2],
            ));
        }
        self.indices.extend(mesh.indices.iter().map(|index| base + *index));
        Ok(self)
    }

    /// Concatenate a skinned mesh verbatim, requiring a shared skin palette.
    pub fn add_skinned_mesh(&mut self, mesh: &MeshData) -> Result<&mut Self> {
        self.require_mode("skin")?;
        if !mesh.skinned() { return Err(KeystoneError::invalid("add_skinned_mesh needs a skinned MeshData")); }
        if self.skin_joints.is_empty() {
            self.skin_joints = mesh.skin_joints.clone();
            self.skin_inverse_bind = mesh.skin_inverse_bind.clone();
        } else if self.skin_joints != mesh.skin_joints {
            return Err(KeystoneError::invalid("skinned merge members must share the joint-name list"));
        } else if self.skin_inverse_bind != mesh.skin_inverse_bind {
            return Err(KeystoneError::invalid("skinned merge members must share the inverse bind matrices"));
        }
        let base = self.positions.len();
        for index in 0..mesh.positions.len() {
            self.positions.push(mesh.positions[index]);
            self.normals.push(mesh.normals[index]);
            self.uvs.push(mesh.uvs.get(index).copied().unwrap_or([0.0, 0.0]));
            self.colors.push(mesh.colors.get(index).copied().unwrap_or(crate::math3d::Vec3::ONE));
            self.joints.push(mesh.joints[index].clone());
            self.weights.push(mesh.weights[index].clone());
        }
        self.indices.extend(mesh.indices.iter().map(|index| base + *index));
        Ok(self)
    }

    pub fn is_empty(&self) -> bool { self.indices.is_empty() }

    pub fn build(&self) -> Result<MeshData> {
        if self.indices.is_empty() { return Err(KeystoneError::invalid("mesh builder has no geometry")); }
        let joints = if self.mode == Some("skin") { self.joints.clone() } else { Vec::new() };
        let weights = if self.mode == Some("skin") { self.weights.clone() } else { Vec::new() };
        MeshData::new(
            self.positions.clone(), self.normals.clone(), self.uvs.clone(),
            self.indices.clone(), self.colors.clone(), joints, weights,
            self.skin_joints.clone(), self.skin_inverse_bind.clone(),
        )
    }
}

impl From<Point> for Vec3 {
    fn from(point: Point) -> Self { Vec3::new(point[0], point[1], point[2]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    #[test]
    fn builder_merges_cube_and_plane() {
        let mut builder = MeshBuilder::new();
        builder.add_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]).unwrap();
        builder.add_mesh(&primitives::plane(2.0).unwrap(), [0.0, 0.0, 0.0], 1.0, [0.5, 1.0, 0.5]).unwrap();
        let mesh = builder.build().unwrap();
        assert_eq!(mesh.vertex_count(), 28);
        assert_eq!(mesh.triangle_count(), 14);
        assert_eq!(mesh.colors.len(), 28);
        assert!(!builder.is_empty());
    }

    #[test]
    fn builder_rejects_degenerate_quad_and_empty_build() {
        let mut builder = MeshBuilder::new();
        assert!(builder.build().is_err());
        assert!(builder.add_quad([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0; 3]).is_err());
    }

    #[test]
    fn add_mesh_matrix_transforms_positions() {
        let mut builder = MeshBuilder::new();
        let matrix = Mat4::translation(2.0, 0.0, 0.0) * Mat4::scale(2.0, 2.0, 2.0);
        builder.add_mesh_matrix(&primitives::cube_default(), matrix, [1.0; 3]).unwrap();
        let mesh = builder.build().unwrap();
        let (low, high) = mesh.bounds().unwrap();
        assert!((low.x - 1.0).abs() < 1e-9);
        assert!((high.x - 3.0).abs() < 1e-9);
    }
}
