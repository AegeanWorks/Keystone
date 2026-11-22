//! Atomic JSON persistence for engine and game state (port of `serialization.py`).

use crate::error::{KeystoneError, Result};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temporary_path(target: &Path) -> std::path::PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or(0);
    let nonce = COUNTER.fetch_add(1, Ordering::Relaxed);
    let suffix = format!(".{}.{}.{}.tmp", std::process::id(), nanos, nonce);
    target.with_file_name(format!(".{name}{suffix}"))
}

/// Write bytes through a unique temp file, fsync, then atomic replace.
pub fn write_bytes_atomic(path: impl AsRef<Path>, payload: &[u8]) -> Result<()> {
    let target = path.as_ref();
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = temporary_path(target);
    let result = (|| -> Result<()> {
        let mut file = File::create(&temporary)?;
        file.write_all(payload)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        let mut last_error = None;
        for attempt in 0..5 {
            // On Windows rename cannot overwrite an existing target.
            if target.exists() && fs::remove_file(target).is_err() {
                last_error = Some("could not replace the existing target".to_string());
                continue;
            }
            match fs::rename(&temporary, target) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    last_error = Some(err.to_string());
                    if attempt + 1 >= 5 { break; }
                    std::thread::sleep(std::time::Duration::from_millis(10 * (attempt + 1)));
                }
            }
        }
        Err(KeystoneError::new(
            crate::error::ErrorKind::Io,
            last_error.unwrap_or_else(|| "atomic replace failed".to_string()),
        ))
    })();
    if temporary.exists() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Write a pretty, key-sorted JSON document, optionally keeping a `.bak` copy.
pub fn write_json_atomic(path: impl AsRef<Path>, payload: &Value, backup: bool) -> Result<()> {
    let target = path.as_ref();
    if backup && target.exists() {
        let mut backup_path = target.as_os_str().to_os_string();
        backup_path.push(".bak");
        fs::copy(target, std::path::PathBuf::from(backup_path))?;
    }
    let mut text = serde_json::to_string_pretty(payload)?;
    text.push('\n');
    write_bytes_atomic(target, text.as_bytes())
}

/// Read a UTF-8 JSON document from disk.
pub fn read_json(path: impl AsRef<Path>) -> Result<Value> {
    let text = fs::read_to_string(path.as_ref())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(serde_json::from_str(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn atomic_write_read_and_backup() {
        let dir = std::env::temp_dir().join(format!("keystone_persist_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nested").join("state.json");
        write_json_atomic(&path, &json!({"b": 2, "a": [1, 2, 3]}), false).unwrap();
        let loaded = read_json(&path).unwrap();
        assert_eq!(loaded["a"][1], 2);
        assert!(fs::read_to_string(&path).unwrap().ends_with('\n'));

        write_json_atomic(&path, &json!({"a": 9}), true).unwrap();
        let backup = read_json(path.with_extension("json.bak")).unwrap();
        assert_eq!(backup["a"][1], 2);
        assert_eq!(read_json(&path).unwrap()["a"], 9);
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
