//! Deterministic portable archives for exported content bundles.
//!
//! KSAR1 stores the bundle manifest and each referenced asset as length-prefixed
//! bytes. Order follows the sorted manifest, so identical inputs produce
//! identical archives without timestamps or host-specific metadata.

use crate::content_bundle::{content_digest, ContentBundle};
use crate::error::{KeystoneError, Result};
use serde_json::to_vec;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 5] = b"KSAR1";
const VERSION: u32 = 1;
const HEADER_BYTES: usize = 15;
const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;

/// Deterministic bundle archive builder and extractor.
pub struct ContentArchive;

impl ContentArchive {
    pub fn export(root: &Path, paths: &[&str]) -> Result<Vec<u8>> {
        let manifest = ContentBundle::build(root, paths)?;
        let manifest_bytes = to_vec(&manifest.to_json())
            .map_err(|error| KeystoneError::invalid(format!("archive manifest serialization failed: {error}")))?;
        let mut bytes = Vec::with_capacity(HEADER_BYTES + manifest_bytes.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&(manifest.entries.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&manifest_bytes);
        for entry in &manifest.entries {
            let asset = fs::read(root.join(&entry.path))?;
            bytes.extend_from_slice(&(entry.path.len() as u16).to_le_bytes());
            bytes.extend_from_slice(entry.path.as_bytes());
            bytes.extend_from_slice(&(asset.len() as u64).to_le_bytes());
            bytes.extend_from_slice(&asset);
        }
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(KeystoneError::invalid("content archive exceeds the size limit"));
        }
        Ok(bytes)
    }

    pub fn write(root: &Path, paths: &[&str], destination: &Path) -> Result<()> {
        let bytes = Self::export(root, paths)?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let temporary = destination.with_extension(format!("tmp-{}-{stamp}", std::process::id()));
        let mut file = File::create_new(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if let Err(error) = fs::rename(&temporary, destination) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
        if let Some(parent) = destination.parent() {
            if let Ok(directory) = File::open(parent) {
                let _ = directory.sync_all();
            }
        }
        Ok(())
    }

    pub fn verify(bytes: &[u8]) -> Result<ContentBundle> {
        let (manifest, entries) = decode(bytes)?;
        for (entry, asset) in manifest.entries.iter().zip(entries) {
            let expected = content_digest(&asset);
            if expected != entry.digest || asset.len() as u64 != entry.len {
                return Err(KeystoneError::invalid(format!("archive digest mismatch for {}", entry.path)));
            }
        }
        Ok(manifest)
    }

    pub fn extract(bytes: &[u8], destination: &Path) -> Result<ContentBundle> {
        let (manifest, entries) = decode(bytes)?;
        for (entry, asset) in manifest.entries.iter().zip(entries) {
            let expected = content_digest(&asset);
            if expected != entry.digest || asset.len() as u64 != entry.len {
                return Err(KeystoneError::invalid(format!("archive digest mismatch for {}", entry.path)));
            }
        }
        for (entry, asset) in manifest.entries.iter().zip(decode(bytes)?.1) {
            let relative = checked_relative(&entry.path)?;
            let target = destination.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(target, asset)?;
        }
        Ok(manifest)
    }
}

fn decode(bytes: &[u8]) -> Result<(ContentBundle, Vec<Vec<u8>>)> {
    if bytes.len() < HEADER_BYTES || bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(KeystoneError::invalid("content archive length is invalid"));
    }
    if &bytes[..MAGIC.len()] != MAGIC {
        return Err(KeystoneError::invalid("content archive magic is invalid"));
    }
    let mut cursor = MAGIC.len();
    let version = read_u32(bytes, &mut cursor)?;
    if version != VERSION {
        return Err(KeystoneError::invalid("unsupported content archive version"));
    }
    let count = read_u32(bytes, &mut cursor)? as usize;
    let manifest_len = read_u32(bytes, &mut cursor)? as usize;
    let manifest_bytes = take(bytes, &mut cursor, manifest_len)?;
    let manifest_value = serde_json::from_slice(manifest_bytes)
        .map_err(|error| KeystoneError::invalid(format!("archive manifest is invalid JSON: {error}")))?;
    let manifest = ContentBundle::from_json(&manifest_value)?;
    if manifest.entries.len() != count {
        return Err(KeystoneError::invalid("archive entry count does not match the manifest"));
    }
    let mut entries = Vec::with_capacity(count);
    for entry in &manifest.entries {
        let path_len = read_u16(bytes, &mut cursor)? as usize;
        let path_bytes = take(bytes, &mut cursor, path_len)?;
        let path = std::str::from_utf8(path_bytes)
            .map_err(|_| KeystoneError::invalid("archive path is not UTF-8"))?;
        if path != entry.path {
            return Err(KeystoneError::invalid("archive path does not match the manifest"));
        }
        let asset_len = read_u64(bytes, &mut cursor)? as usize;
        entries.push(take(bytes, &mut cursor, asset_len)?.to_vec());
    }
    if cursor != bytes.len() {
        return Err(KeystoneError::invalid("content archive has trailing bytes"));
    }
    Ok((manifest, entries))
}

fn read_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16> {
    let slice = take(bytes, cursor, 2)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32> {
    let slice = take(bytes, cursor, 4)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64> {
    let slice = take(bytes, cursor, 8)?;
    let mut value = [0u8; 8];
    value.copy_from_slice(slice);
    Ok(u64::from_le_bytes(value))
}

fn take<'a>(bytes: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8]> {
    let end = cursor.checked_add(len)
        .ok_or_else(|| KeystoneError::invalid("content archive length overflow"))?;
    if end > bytes.len() {
        return Err(KeystoneError::invalid("content archive is truncated"));
    }
    let slice = &bytes[*cursor..end];
    *cursor = end;
    Ok(slice)
}

fn checked_relative(path: &str) -> Result<PathBuf> {
    let candidate = Path::new(path);
    if path.is_empty() || candidate.is_absolute() {
        return Err(KeystoneError::invalid("archive path must be relative"));
    }
    if candidate.components().any(|component| !matches!(component, Component::Normal(_))) {
        return Err(KeystoneError::invalid("archive path contains a non-normal component"));
    }
    Ok(candidate.to_path_buf())
}
