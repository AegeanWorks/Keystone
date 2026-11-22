//! Deterministic linear-blend skinning (port of `keystone.skin`).

use crate::error::{KeystoneError, Result};
use crate::geometry::{MeshData, MAX_SKIN_BONES};
use crate::math3d::{Mat4, Vec3};
use crate::scene::Scene;

/// World-space bone palettes: joint world matrix times inverse bind.
pub fn bone_matrices(scene: &Scene, mesh: &MeshData) -> Result<Vec<Mat4>> {
    if !mesh.skinned() { return Err(KeystoneError::invalid("mesh has no skinning influences")); }
    if mesh.skin_joints.len() > MAX_SKIN_BONES { return Err(KeystoneError::invalid("skin joint count exceeds the bone palette")); }
    let mut bones = Vec::with_capacity(mesh.skin_joints.len());
    for (name, inverse) in mesh.skin_joints.iter().zip(&mesh.skin_inverse_bind) {
        let node = scene.find(name).or_else(|| scene.root.find_by_name(name))
            .ok_or_else(|| KeystoneError::invalid(format!("skin joint {name:?} is missing from the scene")))?;
        bones.push(node.transform.matrix()? * Mat4::new(*inverse));
    }
    Ok(bones)
}

fn rotate_normal(bone: Mat4, normal: Vec3) -> Result<Vec3> {
    let inverse = bone.inverse()?;
    Ok(Vec3::new(
        inverse.m[0] * normal.x + inverse.m[1] * normal.y + inverse.m[2] * normal.z,
        inverse.m[4] * normal.x + inverse.m[5] * normal.y + inverse.m[6] * normal.z,
        inverse.m[8] * normal.x + inverse.m[9] * normal.y + inverse.m[10] * normal.z,
    ))
}

/// Deform one vertex by its influences, mirroring the vertex shader.
pub fn skin_point(
    position: Vec3, normal: Vec3, joints: &[u32], weights: &[f64], bones: &[Mat4],
) -> Result<(Vec3, Vec3)> {
    if joints.is_empty() || joints.len() != weights.len() {
        return Err(KeystoneError::invalid("joints and weights must be non-empty and match"));
    }
    if weights.iter().any(|weight| !weight.is_finite() || *weight < 0.0) {
        return Err(KeystoneError::invalid("skin weights must be finite and non-negative"));
    }
    let total: f64 = weights.iter().sum();
    if total <= 1e-12 { return Err(KeystoneError::invalid("skin weights must have a positive sum")); }
    let (mut px, mut py, mut pz) = (0.0, 0.0, 0.0);
    let (mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0);
    for (joint, weight) in joints.iter().zip(weights) {
        let index = *joint as usize;
        if index >= bones.len() { return Err(KeystoneError::invalid("skin joint index is out of range")); }
        let weight = *weight / total;
        let moved = bones[index].transform_point(position)?;
        let rotated = rotate_normal(bones[index], normal)?;
        px += weight * moved.x; py += weight * moved.y; pz += weight * moved.z;
        nx += weight * rotated.x; ny += weight * rotated.y; nz += weight * rotated.z;
    }
    let length = (nx * nx + ny * ny + nz * nz).sqrt();
    let deformed_normal = if length > 1e-12 {
        Vec3::new(nx / length, ny / length, nz / length)
    } else { normal };
    Ok((Vec3::new(px, py, pz), deformed_normal))
}

/// Deform a whole skinned mesh using its bound joints.
pub fn skin_mesh(mesh: &MeshData, bones: &[Mat4]) -> Result<MeshData> {
    let mut positions = Vec::with_capacity(mesh.positions.len());
    let mut normals = Vec::with_capacity(mesh.normals.len());
    for index in 0..mesh.positions.len() {
        let (position, normal) = skin_point(
            mesh.positions[index], mesh.normals[index],
            &mesh.joints[index], &mesh.weights[index], bones,
        )?;
        positions.push(position);
        normals.push(normal);
    }
    MeshData::new(
        positions, normals, mesh.uvs.clone(), mesh.indices.clone(),
        mesh.colors.clone(), mesh.joints.clone(), mesh.weights.clone(),
        mesh.skin_joints.clone(), mesh.skin_inverse_bind.clone(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;
    use crate::scene::Node;

    fn skinned() -> MeshData {
        let mut mesh = primitives::cube_default();
        mesh.joints = vec![vec![0]; mesh.vertex_count()];
        mesh.weights = vec![vec![1.0]; mesh.vertex_count()];
        mesh.skin_joints = vec!["joint".to_string()];
        mesh.skin_inverse_bind = vec![Mat4::identity().flat()];
        mesh
    }

    #[test]
    fn resolves_palettes_and_deforms() {
        let mut scene = Scene::new("demo");
        let mut joint = Node::new("joint").with_id("joint").unwrap();
        joint.transform = crate::scene::Transform::with_position(Vec3::new(1.0, 0.0, 0.0)).unwrap();
        scene.add(joint).unwrap();
        let mesh = skinned();
        let bones = bone_matrices(&scene, &mesh).unwrap();
        assert_eq!(bones.len(), 1);
        let deformed = skin_mesh(&mesh, &bones).unwrap();
        assert_eq!(deformed.vertex_count(), mesh.vertex_count());
        assert!(deformed.positions[0].x > mesh.positions[0].x);
        assert!(bone_matrices(&Scene::new("empty"), &mesh).is_err());
    }
}
