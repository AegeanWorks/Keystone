//! Soft-delete helpers for file-backed libraries (port of `library_trash.py`).

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TRASH_DIRECTORY: &str = ".trash";
static COUNTER: AtomicU64 = AtomicU64::new(0);

fn trash_root(directory: &Path) -> PathBuf { directory.join(TRASH_DIRECTORY) }

/// Move one library file into the trash directory and return its new path.
pub fn move_to_trash(path: impl AsRef<Path>, suffix: &str) -> Result<PathBuf> {
    let path = path.as_ref();
    let root = trash_root(path.parent().unwrap_or(Path::new(".")));
    fs::create_dir_all(&root)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("entry");
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or(0);
    let nonce = COUNTER.fetch_add(1, Ordering::Relaxed);
    let target = root.join(format!("{stem}.{nanos:x}{nonce:x}{suffix}"));
    fs::rename(path, &target)?;
    Ok(target)
}

fn original_name(trash_name: &str) -> String {
    let stem = Path::new(trash_name).file_stem().and_then(|s| s.to_str()).unwrap_or(trash_name);
    match stem.rsplit_once('.') {
        Some((name, _)) => name.to_string(),
        None => stem.to_string(),
    }
}

/// JSON-safe summaries of trashed entries in stable order.
pub fn trash_entries(directory: impl AsRef<Path>, suffix: &str) -> Result<Vec<Value>> {
    let root = trash_root(directory.as_ref());
    if !root.is_dir() { return Ok(Vec::new()); }
    let mut paths: Vec<PathBuf> = fs::read_dir(&root)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_file() && path.to_string_lossy().ends_with(suffix))
        .collect();
    paths.sort();
    let mut entries = Vec::new();
    for path in paths {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        entries.push(json!({
            "name": original_name(name),
            "trash": name,
            "source": path.to_string_lossy().replace('\\', "/"),
        }));
    }
    Ok(entries)
}

/// Move one trashed entry back into the library without overwriting.
pub fn restore_from_trash<F>(
    directory: impl AsRef<Path>, trash_name: &str, suffix: &str, validate_name: F,
) -> Result<PathBuf>
where
    F: Fn(&str) -> Result<String>,
{
    if trash_name.trim().is_empty() {
        return Err(KeystoneError::invalid("trash entry must be a non-blank file name"));
    }
    if Path::new(trash_name).file_name().and_then(|s| s.to_str()) != Some(trash_name) {
        return Err(KeystoneError::invalid("trash entry must be a file name, not a path"));
    }
    let source = trash_root(directory.as_ref()).join(trash_name);
    if !source.is_file() {
        return Err(KeystoneError::invalid(format!("no trashed entry {trash_name:?}")));
    }
    if source.extension().and_then(|s| s.to_str()).map(|s| format!(".{s}")).as_deref() != Some(suffix) {
        return Err(KeystoneError::invalid(format!("trash entry must use the {suffix} suffix")));
    }
    let name = validate_name(&original_name(trash_name))?;
    let target = directory.as_ref().join(format!("{name}{suffix}"));
    if target.exists() {
        return Err(KeystoneError::invalid(format!("library entry {name:?} already exists")));
    }
    fs::rename(&source, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_round_trip() {
        let dir = std::env::temp_dir().join(format!("keystone_trash_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("entry.kprefab");
        fs::write(&file, b"data").unwrap();
        let trashed = move_to_trash(&file, ".kprefab").unwrap();
        assert!(!file.exists());
        let entries = trash_entries(&dir, ".kprefab").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["name"], "entry");
        let restored = restore_from_trash(&dir, trashed.file_name().unwrap().to_str().unwrap(), ".kprefab", |name| Ok(name.to_string())).unwrap();
        assert_eq!(restored, file);
        assert!(file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
