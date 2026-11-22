// 1:1 counterpart of Python keystone/gltf/materials.py
pub use crate::geometry::Material;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::materials::Material::default().roughness, 0.7);
    }
}
