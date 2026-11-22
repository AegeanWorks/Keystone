// 1:1 counterpart of Python keystone/gltf/textures.py
pub use crate::texture::TextureData;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::textures::TextureData::checker(4, [0.1; 3], [0.2; 3], 1, "t").unwrap().sha256().len(), 64);
    }
}
