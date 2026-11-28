//! Deterministic platform launcher payloads and integrity verification.
//! The launchers are small, self-contained scripts/pages that print the
//! package label, so a built bundle can be structurally and actually probed.

use crate::content_build::Platform;
use crate::error::{KeystoneError, Result};
use crate::rng::sha256;
use serde_json::{json, Value};

/// A written launcher with its platform, path, bytes and digest.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchArtifact {
    pub platform: Platform,
    pub path: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

fn hex(bytes: &[u8]) -> String {
    sha256(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Build a deterministic launcher for one platform and package label.
pub fn build_launcher(platform: Platform, label: &str) -> Result<LaunchArtifact> {
    if label.trim().is_empty() { return Err(KeystoneError::invalid("launcher label must be non-blank")); }
    let (path, bytes) = match platform {
        Platform::Windows => (
            "run.cmd".to_string(),
            format!("@echo off\r\necho Keystone {label}\r\necho ready\r\n").into_bytes(),
        ),
        Platform::Linux => (
            "run.sh".to_string(),
            format!("#!/bin/sh\necho \"Keystone {label}\"\necho \"ready\"\n").into_bytes(),
        ),
        Platform::Web => (
            "index.html".to_string(),
            format!("<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>{label}</title></head><body data-launch=\"{label}\">Keystone {label}</body></html>\n").into_bytes(),
        ),
    };
    let digest = hex(&bytes);
    Ok(LaunchArtifact { platform, path, bytes, sha256: digest })
}

/// Verify a launcher's digest, size and platform marker.
pub fn verify_launcher(artifact: &LaunchArtifact) -> Result<Value> {
    if artifact.bytes.is_empty() || artifact.bytes.len() > 65_536 {
        return Err(KeystoneError::invalid("launcher payload has invalid size"));
    }
    if hex(&artifact.bytes) != artifact.sha256 {
        return Err(KeystoneError::invalid("launcher digest mismatch"));
    }
    let marker: &[u8] = match artifact.platform {
        Platform::Windows => b"@echo off",
        Platform::Linux => b"#!/bin/sh",
        Platform::Web => b"<!doctype html>",
    };
    if !artifact.bytes.starts_with(marker) {
        return Err(KeystoneError::invalid("launcher platform marker missing"));
    }
    Ok(json!({
        "schema": 1, "platform": artifact.platform.as_str(),
        "path": artifact.path, "sha256": artifact.sha256,
        "bytes": artifact.bytes.len(), "valid": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_digest_is_hex() {
        let artifact = build_launcher(Platform::Windows, "demo").unwrap();
        assert_eq!(artifact.sha256.len(), 64);
        assert!(artifact.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn verification_rejects_wrong_marker() {
        let mut artifact = build_launcher(Platform::Web, "demo").unwrap();
        artifact.bytes = b"wrong".to_vec();
        assert!(verify_launcher(&artifact).is_err());
    }
}
