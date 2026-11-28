//! Deterministic portable archives for exported content bundles.
//!
//! KSAR1 stores the bundle manifest and each referenced asset as length-prefixed
//! bytes. Order follows the sorted manifest, so identical inputs produce
//! identical archives without timestamps or host-specific metadata.

use crate::content_bundle::{content_digest, ContentBundle};
use crate::netcode::auth::hmac_sha256;
use crate::error::{KeystoneError, Result};
use serde_json::to_vec;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 5] = b"KSAR1";
const VERSION: u32 = 1;
const MAGIC_COMPRESSED: &[u8; 5] = b"KSAR2";
const VERSION_COMPRESSED: u32 = 2;
const FLAG_RAW: u8 = 0;
const FLAG_RLE: u8 = 1;
const MAGIC_SIGNED: &[u8; 5] = b"KSAR3";
const TAG_BYTES: usize = 32;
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

    /// Export a byte-stable KSAR2 archive with deterministic run-length compression.
    pub fn export_compressed(root: &Path, paths: &[&str]) -> Result<Vec<u8>> {
        let manifest = ContentBundle::build(root, paths)?;
        let manifest_bytes = to_vec(&manifest.to_json())
            .map_err(|error| KeystoneError::invalid(format!("archive manifest serialization failed: {error}")))?;
        let mut bytes = Vec::with_capacity(HEADER_BYTES + manifest_bytes.len());
        bytes.extend_from_slice(MAGIC_COMPRESSED);
        bytes.extend_from_slice(&VERSION_COMPRESSED.to_le_bytes());
        bytes.extend_from_slice(&(manifest.entries.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&manifest_bytes);
        for entry in &manifest.entries {
            let asset = fs::read(root.join(&entry.path))?;
            let encoded = rle_encode(&asset);
            let (flag, stored) = if encoded.len() < asset.len() {
                (FLAG_RLE, encoded)
            } else {
                (FLAG_RAW, asset)
            };
            bytes.extend_from_slice(&(entry.path.len() as u16).to_le_bytes());
            bytes.extend_from_slice(entry.path.as_bytes());
            bytes.push(flag);
            bytes.extend_from_slice(&(stored.len() as u64).to_le_bytes());
            bytes.extend_from_slice(&stored);
        }
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(KeystoneError::invalid("content archive exceeds the size limit"));
        }
        Ok(bytes)
    }

    /// Export a KSAR3 archive with a trailing HMAC-SHA256 tag over all prior bytes.
    pub fn export_signed(root: &Path, paths: &[&str], key: &[u8]) -> Result<Vec<u8>> {
        let mut bytes = Self::export_compressed(root, paths)?;
        bytes[..MAGIC.len()].copy_from_slice(MAGIC_SIGNED);
        let tag = hmac_sha256(key, &bytes);
        bytes.extend_from_slice(&tag);
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(KeystoneError::invalid("signed content archive exceeds the size limit"));
        }
        Ok(bytes)
    }

    /// Verify a signed archive's tag before decoding its manifest and payloads.
    pub fn verify_with_key(bytes: &[u8], key: &[u8]) -> Result<ContentBundle> {
        let authenticated = authenticated_bytes(bytes, key)?;
        Self::verify(&authenticated)
    }

    /// Authenticate a signed archive before writing any extracted file.
    pub fn extract_with_key(bytes: &[u8], key: &[u8], destination: &Path) -> Result<ContentBundle> {
        let authenticated = authenticated_bytes(bytes, key)?;
        Self::extract(&authenticated, destination)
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

fn authenticated_bytes(bytes: &[u8], key: &[u8]) -> Result<Vec<u8>> {
    if !bytes.starts_with(MAGIC_SIGNED) || bytes.len() < HEADER_BYTES + TAG_BYTES {
        return Err(KeystoneError::invalid("signed content archive is truncated"));
    }
    let split = bytes.len() - TAG_BYTES;
    let expected = hmac_sha256(key, &bytes[..split]);
    let mismatch = expected.iter().zip(&bytes[split..]).fold(0u8, |difference, (a, b)| difference | (a ^ b));
    if mismatch != 0 {
        return Err(KeystoneError::invalid("signed content archive tag is invalid"));
    }
    let mut data = bytes[..split].to_vec();
    data[..MAGIC.len()].copy_from_slice(MAGIC_COMPRESSED);
    Ok(data)
}

fn decode(bytes: &[u8]) -> Result<(ContentBundle, Vec<Vec<u8>>)> {
    if bytes.len() < HEADER_BYTES || bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(KeystoneError::invalid("content archive length is invalid"));
    }
    let compressed = if bytes.starts_with(MAGIC) {
        false
    } else if bytes.starts_with(MAGIC_COMPRESSED) {
        true
    } else {
        return Err(KeystoneError::invalid("content archive magic is invalid"));
    };
    let mut cursor = MAGIC.len();
    let version = read_u32(bytes, &mut cursor)?;
    let expected_version = if compressed { VERSION_COMPRESSED } else { VERSION };
    if version != expected_version {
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
        let flag = if compressed { read_u8(bytes, &mut cursor)? } else { FLAG_RAW };
        let stored_len = read_u64(bytes, &mut cursor)? as usize;
        let stored = take(bytes, &mut cursor, stored_len)?;
        let asset = match flag {
            FLAG_RAW => stored.to_vec(),
            FLAG_RLE => {
                let expected = usize::try_from(entry.len)
                    .map_err(|_| KeystoneError::invalid("archive entry length is too large"))?;
                rle_decode(stored, expected)?
            }
            _ => return Err(KeystoneError::invalid("archive entry flag is invalid")),
        };
        entries.push(asset);
    }
    if cursor != bytes.len() {
        return Err(KeystoneError::invalid("content archive has trailing bytes"));
    }
    Ok((manifest, entries))
}

fn read_u8(bytes: &[u8], cursor: &mut usize) -> Result<u8> {
    let slice = take(bytes, cursor, 1)?;
    Ok(slice[0])
}

fn rle_encode(bytes: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let value = bytes[index];
        let mut end = index + 1;
        while end < bytes.len() && bytes[end] == value && end - index < u8::MAX as usize {
            end += 1;
        }
        encoded.push((end - index) as u8);
        encoded.push(value);
        index = end;
    }
    encoded
}

fn rle_decode(bytes: &[u8], expected: usize) -> Result<Vec<u8>> {
    if bytes.len() % 2 != 0 {
        return Err(KeystoneError::invalid("archive RLE payload has an incomplete run"));
    }
    let mut decoded = Vec::with_capacity(expected);
    for pair in bytes.chunks_exact(2) {
        let count = pair[0] as usize;
        if count == 0 {
            return Err(KeystoneError::invalid("archive RLE run is empty"));
        }
        decoded.extend(std::iter::repeat_n(pair[1], count));
        if decoded.len() > expected {
            return Err(KeystoneError::invalid("archive RLE payload exceeds the manifest length"));
        }
    }
    if decoded.len() != expected {
        return Err(KeystoneError::invalid("archive RLE payload length does not match the manifest"));
    }
    Ok(decoded)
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
