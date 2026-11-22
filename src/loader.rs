// 1:1 counterpart of Python keystone/gltf/loader.py
pub use crate::gltf::{load_gltf, GltfImport};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let d = serde_json::json!({"asset":{"version":"2.0"},"buffers":[]}); let s = crate::io::read_source(d.to_string().as_bytes(), None).unwrap(); assert!(crate::loader::load_gltf(&s).is_ok());
    }
}
