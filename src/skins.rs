// 1:1 counterpart of Python keystone/gltf/skins.py
pub use crate::skin::{bone_matrices, skin_mesh, skin_point};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert!(crate::skins::bone_matrices(&crate::scene::Scene::new("d"), &crate::primitives::cube_default()).is_err());
    }
}
