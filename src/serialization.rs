//! Atomic JSON helpers (port of `keystone.serialization`).
//!
//! The implementation lives in `persistence`; this module provides the
//! Python-facing names so adapters can use either path.

pub use crate::persistence::{read_json, write_bytes_atomic, write_json_atomic};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn reexports_round_trip() {
        let dir = std::env::temp_dir().join(format!("keystone_serialization_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.json");
        write_json_atomic(&path, &json!({"a": 1}), false).unwrap();
        assert_eq!(read_json(&path).unwrap()["a"], 1);
        write_bytes_atomic(dir.join("bin"), b"bytes").unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
