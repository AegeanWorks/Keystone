//! Command-line surface shared by the binary (port of `keystone/__main__.py`).

use serde_json::{json, Value};

/// The flags accepted by the Rust CLI.
pub const FLAGS: &[&str] = &[
    "--help", "--version", "--describe", "--simulate", "--seed", "--frames",
    "--headless", "--size", "--out",
];

/// A machine-readable CLI description for AI clients.
pub fn describe_cli() -> Value {
    json!({
        "schema": 1,
        "engine": "rust",
        "flags": FLAGS,
        "example": "keystone --headless --size 320x240 --out frame.png --frames 1",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_flags() {
        let doc = describe_cli();
        assert_eq!(doc["engine"], "rust");
        assert_eq!(doc["flags"].as_array().unwrap().len(), FLAGS.len());
        assert!(FLAGS.contains(&"--headless"));
    }
}
