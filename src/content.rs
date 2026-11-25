//! Stable SHA-256 content digests for mesh and material payloads.
//! Port of `keystone.content`.

use crate::error::{KeystoneError, Result};
use crate::geometry::{Material, MeshData};
use crate::rng::sha256;

pub const DIGEST_CACHE_LIMIT: usize = 1024;

fn f64_bytes(value: f64) -> [u8; 8] { value.to_le_bytes() }
fn i32_bytes(value: i32) -> [u8; 4] { value.to_le_bytes() }
fn count_bytes(count: usize) -> [u8; 8] { (count as u64).to_le_bytes() }

fn hex(data: &[u8]) -> String {
    sha256(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Stable SHA-256 content digest of one mesh payload.
pub fn mesh_digest(mesh: &MeshData) -> Result<String> {
    let mut data = Vec::new();
    for group in [&mesh.positions, &mesh.normals] {
        data.extend_from_slice(&count_bytes(group.len()));
        for item in group {
            for value in item.as_array() { data.extend_from_slice(&f64_bytes(value)); }
        }
    }
    data.extend_from_slice(&count_bytes(mesh.uvs.len()));
    for uv in &mesh.uvs {
        for value in uv { data.extend_from_slice(&f64_bytes(*value)); }
    }
    data.extend_from_slice(&count_bytes(mesh.colors.len()));
    for color in &mesh.colors {
        for value in color.as_array() { data.extend_from_slice(&f64_bytes(value)); }
    }
    data.extend_from_slice(&count_bytes(mesh.joints.len()));
    for item in &mesh.joints {
        data.extend_from_slice(&count_bytes(item.len()));
        for joint in item { data.extend_from_slice(&i32_bytes(*joint as i32)); }
    }
    data.extend_from_slice(&count_bytes(mesh.weights.len()));
    for item in &mesh.weights {
        data.extend_from_slice(&count_bytes(item.len()));
        for value in item { data.extend_from_slice(&f64_bytes(*value)); }
    }
    data.extend_from_slice(&count_bytes(mesh.skin_inverse_bind.len()));
    for item in &mesh.skin_inverse_bind {
        data.extend_from_slice(&count_bytes(item.len()));
        for value in item { data.extend_from_slice(&f64_bytes(*value)); }
    }
    data.extend_from_slice(&count_bytes(mesh.skin_joints.len()));
    for name in &mesh.skin_joints {
        let encoded = name.as_bytes();
        data.extend_from_slice(&count_bytes(encoded.len()));
        data.extend_from_slice(encoded);
    }
    data.extend_from_slice(&count_bytes(mesh.indices.len()));
    for index in &mesh.indices { data.extend_from_slice(&i32_bytes(*index as i32)); }
    Ok(hex(&data))
}

/// Stable SHA-256 content digest of one material payload (no texture attached).
pub fn material_digest(material: &Material) -> Result<String> {
    if ![material.specular, material.shininess, material.checker_scale,
         material.metallic, material.roughness, material.opacity].iter().all(|value| value.is_finite()) {
        return Err(KeystoneError::invalid("material values must be finite"));
    }
    if !(0.0..=1.0).contains(&material.opacity) {
        return Err(KeystoneError::invalid("material opacity must be within [0, 1]"));
    }
    let mut data = Vec::with_capacity(12 * 8);
    for value in material.color.as_array() { data.extend_from_slice(&f64_bytes(value)); }
    for value in [material.specular, material.shininess, material.checker_scale,
                  material.metallic, material.roughness] {
        data.extend_from_slice(&f64_bytes(value));
    }
    for value in material.emissive.as_array() { data.extend_from_slice(&f64_bytes(value)); }
    // Opaque is the legacy value: omitting it keeps existing content ids and
    // parity vectors stable while transparent materials gain distinct ids.
    if material.opacity != 1.0 {
        data.extend_from_slice(b"opacity");
        data.extend_from_slice(&f64_bytes(material.opacity));
    }
    Ok(hex(&data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Vec3;
    use crate::primitives;

    #[test]
    fn digests_are_stable_and_content_addressable() {
        let a = primitives::cube(1.0).unwrap();
        let b = primitives::cube(1.0).unwrap();
        assert_eq!(mesh_digest(&a).unwrap(), mesh_digest(&b).unwrap());
        assert_ne!(mesh_digest(&a).unwrap(), mesh_digest(&primitives::plane(1.0).unwrap()).unwrap());
        assert_eq!(mesh_digest(&a).unwrap().len(), 64);
        assert_eq!(material_digest(&Material::default()).unwrap(), material_digest(&Material::default()).unwrap());
    }

    #[test]
    fn material_digest_changes_with_parameters() {
        let mut material = Material::default();
        let first = material_digest(&material).unwrap();
        material.roughness = 0.2;
        assert_ne!(material_digest(&material).unwrap(), first);
        let _ = Vec3::ZERO;
    }
}
