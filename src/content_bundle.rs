//! Deterministic production content bundle manifests.
//!
//! Manifests sort their entries and store a per-file FNV-1a digest so packaging
//! is reproducible and changed assets are detected before export.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BUNDLE_VERSION: u32 = 1;
pub const MAX_BUNDLE_FILE_BYTES: usize = 16 * 1024 * 1024;

/// One file recorded in a content bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleEntry {
    pub path: String,
    pub len: u64,
    pub digest: u64,
}

/// Reproducible manifest for a set of project files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentBundle {
    pub version: u32,
    pub entries: Vec<BundleEntry>,
}

impl ContentBundle {
    pub fn build(root: &Path, paths: &[&str]) -> Result<Self> {
        let canonical_root = root.canonicalize()?;
        let mut entries = Vec::with_capacity(paths.len());
        for relative in paths {
            let relative_path = checked_relative(relative)?;
            let candidate = canonical_root.join(&relative_path);
            let canonical_file = candidate.canonicalize()?;
            canonical_file.strip_prefix(&canonical_root)
                .map_err(|_| KeystoneError::invalid("content bundle path escapes the project root"))?;
            let metadata = fs::metadata(&canonical_file)?;
            if !metadata.is_file() || metadata.len() as usize > MAX_BUNDLE_FILE_BYTES {
                return Err(KeystoneError::invalid("content bundle file is missing or too large"));
            }
            let bytes = fs::read(&canonical_file)?;
            let normalized = relative_path.to_string_lossy().replace('\\', "/");
            entries.push(BundleEntry {
                path: normalized,
                len: metadata.len(),
                digest: fnv1a64(&bytes),
            });
        }
        entries.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(Self { version: BUNDLE_VERSION, entries })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "version": self.version,
            "entries": self.entries.iter().map(|entry| json!({
                "path": entry.path,
                "len": entry.len,
                "digest": entry.digest,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let version = value.get("version")
            .and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("content bundle version is missing"))?;
        if version != BUNDLE_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported content bundle version"));
        }
        let entries = value.get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("content bundle entries are missing"))?;
        let mut entries = entries.iter().map(|entry| {
            Ok(BundleEntry {
                path: entry.get("path").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("bundle entry path is missing"))?
                    .to_string(),
                len: entry.get("len").and_then(Value::as_u64)
                    .ok_or_else(|| KeystoneError::invalid("bundle entry length is missing"))?,
                digest: entry.get("digest").and_then(Value::as_u64)
                    .ok_or_else(|| KeystoneError::invalid("bundle entry digest is missing"))?,
            })
        }).collect::<Result<Vec<_>>>()?;
        entries.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(Self { version: BUNDLE_VERSION, entries })
    }

    pub fn verify(&self, root: &Path) -> Result<bool> {
        let paths = self.entries.iter()
            .map(|entry| entry.path.as_str())
            .collect::<Vec<_>>();
        Ok(*self == Self::build(root, &paths)?)
    }

    /// Atomically write this manifest as deterministic JSON bytes.
    pub fn write(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.to_json())
            .map_err(|error| KeystoneError::invalid(format!("content manifest serialization failed: {error}")))?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let temporary = path.with_extension(format!("tmp-{}-{stamp}", std::process::id()));
        let mut file = File::create_new(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
        if let Some(parent) = path.parent() {
            if let Ok(directory) = File::open(parent) {
                let _ = directory.sync_all();
            }
        }
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        let value = serde_json::from_slice(&bytes)
            .map_err(|error| KeystoneError::invalid(format!("content manifest is invalid JSON: {error}")))?;
        Self::from_json(&value)
    }

    pub fn digest(&self, path: &str) -> Option<u64> {
        self.entries.iter().find(|entry| entry.path == path).map(|entry| entry.digest)
    }
}

fn checked_relative(path: &str) -> Result<PathBuf> {
    let candidate = Path::new(path);
    if path.is_empty() || candidate.is_absolute() {
        return Err(KeystoneError::invalid("content bundle path must be relative"));
    }
    if candidate.components().any(|component| !matches!(component, Component::Normal(_))) {
        return Err(KeystoneError::invalid("content bundle path contains a non-normal component"));
    }
    Ok(candidate.to_path_buf())
}

/// Deterministic FNV-1a digest used by bundle manifests and archives.
pub fn content_digest(bytes: &[u8]) -> u64 {
    fnv1a64(bytes)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
