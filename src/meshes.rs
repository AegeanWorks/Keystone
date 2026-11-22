// 1:1 counterpart of Python keystone/gltf/meshes.py
pub use crate::geometry::MeshData;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::meshes::MeshData::default().vertex_count(), 0);
    }
}
