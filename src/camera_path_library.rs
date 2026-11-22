//! File-backed camera path libraries (port of `keystone.camera_path_library`).

use crate::camera_path::{CameraPath, CameraPathPlayer};
use crate::error::{KeystoneError, Result};
use crate::library_trash::{move_to_trash, restore_from_trash, trash_entries};
use crate::persistence::{read_json, write_json_atomic};
use crate::prefab_library::validate_library_name;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const CAMERA_PATH_SUFFIX: &str = ".kpath";

#[derive(Debug, Clone, PartialEq)]
pub struct CameraPathEntry {
    pub name: String,
    pub path: PathBuf,
    pub key_count: Option<usize>,
    pub duration: Option<f64>,
    pub error: Option<String>,
}

impl CameraPathEntry {
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "key_count": self.key_count,
            "duration": self.duration,
            "source": self.path.to_string_lossy().replace('\\', "/"),
            "error": self.error,
        })
    }
}

/// Discover, save and load `.kpath` files in one directory.
pub struct CameraPathLibrary {
    pub directory: PathBuf,
}

impl CameraPathLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self { directory: directory.as_ref().to_path_buf() }
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf> {
        Ok(self.directory.join(format!("{}{}", validate_library_name(name)?, CAMERA_PATH_SUFFIX)))
    }

    pub fn save(&self, name: &str, path: &CameraPath) -> Result<CameraPathEntry> {
        let selected = validate_library_name(name)?;
        let target = self.path_for(&selected)?;
        if let Some(parent) = target.parent() { fs::create_dir_all(parent)?; }
        write_json_atomic(&target, &path.to_json(), false)?;
        Ok(CameraPathEntry {
            name: selected, path: target,
            key_count: Some(path.keys.len()), duration: Some(path.duration), error: None,
        })
    }

    pub fn load(&self, name: &str) -> Result<CameraPath> {
        let target = self.path_for(name)?;
        if !target.is_file() { return Err(KeystoneError::invalid(format!("no saved camera path {name:?}"))); }
        CameraPath::from_json(&read_json(&target)?)
    }

    pub fn preview(&self, name: &str, time: f64) -> Result<Value> {
        let mut player = CameraPathPlayer::new(self.load(name)?, None, 1.0)?;
        let pose = player.seek(time)?;
        Ok(json!({
            "time": player.time,
            "position": [pose.position.x, pose.position.y, pose.position.z],
            "fov_y": pose.fov_y,
            "yaw": pose.yaw(),
            "pitch": pose.pitch(),
        }))
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<CameraPathEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return self.entry(old); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved camera path {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("camera path {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        fs::remove_file(&old_path)?;
        self.entry(new)
    }

    pub fn duplicate(&self, old: &str, new: &str) -> Result<CameraPathEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return Err(KeystoneError::invalid("duplicate target must differ from the source")); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved camera path {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("camera path {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        self.entry(new)
    }

    pub fn delete(&self, name: &str) -> Result<PathBuf> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved camera path {name:?}"))); }
        move_to_trash(&path, CAMERA_PATH_SUFFIX)?;
        Ok(path)
    }

    pub fn trash(&self) -> Result<Vec<Value>> { trash_entries(&self.directory, CAMERA_PATH_SUFFIX) }

    pub fn restore(&self, trash_name: &str) -> Result<CameraPathEntry> {
        let path = restore_from_trash(&self.directory, trash_name, CAMERA_PATH_SUFFIX, validate_library_name)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        self.entry(name)
    }

    pub fn entry(&self, name: &str) -> Result<CameraPathEntry> {
        let path = self.path_for(name)?;
        match self.load(name) {
            Ok(camera_path) => Ok(CameraPathEntry {
                name: name.to_string(), path,
                key_count: Some(camera_path.keys.len()), duration: Some(camera_path.duration),
                error: None,
            }),
            Err(error) => Ok(CameraPathEntry {
                name: name.to_string(), path, key_count: None, duration: None,
                error: Some(error.to_string()),
            }),
        }
    }

    pub fn entries(&self) -> Result<Vec<CameraPathEntry>> {
        if !self.directory.exists() { return Ok(Vec::new()); }
        if !self.directory.is_dir() { return Err(KeystoneError::invalid("camera path library path is not a directory")); }
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.directory)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.to_string_lossy().ends_with(CAMERA_PATH_SUFFIX))
            .collect();
        paths.sort();
        let mut entries = Vec::new();
        for path in paths {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match validate_library_name(name) {
                Ok(_) => entries.push(self.entry(name)?),
                Err(error) => entries.push(CameraPathEntry {
                    name: name.to_string(), path, key_count: None, duration: None,
                    error: Some(error.to_string()),
                }),
            }
        }
        Ok(entries)
    }

    pub fn describe(&self) -> Result<Vec<Value>> {
        Ok(self.entries()?.iter().map(CameraPathEntry::describe).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera_path::CameraKey;
    use crate::math3d::{Quat, Vec3};

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keystone_pathlib_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn demo_path() -> CameraPath {
        CameraPath::new(vec![
            CameraKey::new(0.0, Vec3::ZERO, Quat::IDENTITY, 60.0).unwrap(),
            CameraKey::new(2.0, Vec3::RIGHT, Quat::IDENTITY, 60.0).unwrap(),
        ], false, None).unwrap()
    }

    #[test]
    fn save_preview_and_library_mutations() {
        let dir = temp_dir();
        let library = CameraPathLibrary::new(&dir);
        let entry = library.save("dolly", &demo_path()).unwrap();
        assert_eq!(entry.key_count, Some(2));
        assert_eq!(library.preview("dolly", 1.0).unwrap()["time"], 1.0);
        assert_eq!(library.rename("dolly", "orbit").unwrap().name, "orbit");
        assert_eq!(library.duplicate("orbit", "crane").unwrap().duration, Some(2.0));
        let deleted = library.delete("crane").unwrap();
        assert!(!deleted.exists());
        let trash = library.trash().unwrap();
        let name = trash[0]["trash"].as_str().unwrap();
        assert_eq!(library.restore(name).unwrap().name, "crane");
        assert_eq!(library.describe().unwrap().len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
