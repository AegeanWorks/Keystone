// 1:1 counterpart of Python keystone/gltf/io.py
pub use crate::gltf::{load_buffers, read_file, read_source, GltfSource};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let s = crate::io::read_source(br#"{"asset":{"version":"2.0"}}"#, None).unwrap(); assert_eq!(s.document["asset"]["version"], "2.0");
    }
}
