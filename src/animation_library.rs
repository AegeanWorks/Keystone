//! File-backed animation clip libraries (port of `keystone.animation_library`).

use crate::animation::AnimationClip;
use crate::error::{KeystoneError, Result};
use crate::library_trash::{move_to_trash, restore_from_trash, trash_entries};
use crate::persistence::{read_json, write_json_atomic};
use crate::prefab_library::validate_library_name;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const ANIMATION_SUFFIX: &str = ".kanim";

#[derive(Debug, Clone, PartialEq)]
pub struct AnimationEntry {
    pub name: String,
    pub path: PathBuf,
    pub duration: Option<f64>,
    pub track_count: Option<usize>,
    pub error: Option<String>,
}

impl AnimationEntry {
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "duration": self.duration,
            "track_count": self.track_count,
            "source": self.path.to_string_lossy().replace('\\', "/"),
            "error": self.error,
        })
    }
}

/// Discover, save and load `.kanim` clips in one directory.
pub struct AnimationLibrary {
    pub directory: PathBuf,
}

impl AnimationLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self { directory: directory.as_ref().to_path_buf() }
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf> {
        Ok(self.directory.join(format!("{}{}", validate_library_name(name)?, ANIMATION_SUFFIX)))
    }

    pub fn save(&self, name: &str, clip: &AnimationClip) -> Result<AnimationEntry> {
        let selected = validate_library_name(name)?;
        if clip.name != selected {
            return Err(KeystoneError::invalid(format!(
                "clip name {:?} does not match library name {selected:?}", clip.name
            )));
        }
        let path = self.path_for(&selected)?;
        if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
        write_json_atomic(&path, &clip.to_json(), false)?;
        self.entry(&selected)
    }

    pub fn load(&self, name: &str) -> Result<AnimationClip> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved animation {name:?}"))); }
        AnimationClip::from_json(&read_json(&path)?)
            .map_err(|error| KeystoneError::invalid(format!("could not load animation {name:?}: {error}")))
    }

    pub fn delete(&self, name: &str) -> Result<PathBuf> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved animation {name:?}"))); }
        move_to_trash(&path, ANIMATION_SUFFIX)?;
        Ok(path)
    }

    pub fn trash(&self) -> Result<Vec<Value>> { trash_entries(&self.directory, ANIMATION_SUFFIX) }

    pub fn restore(&self, trash_name: &str) -> Result<AnimationEntry> {
        let path = restore_from_trash(&self.directory, trash_name, ANIMATION_SUFFIX, validate_library_name)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        self.entry(name)
    }

    pub fn entry(&self, name: &str) -> Result<AnimationEntry> {
        let path = self.path_for(name)?;
        match self.load(name) {
            Ok(clip) => {
                let track_count = clip.position_tracks.len() + clip.rotation_tracks.len() + clip.scale_tracks.len();
                Ok(AnimationEntry {
                    name: name.to_string(), path, duration: Some(clip.duration()),
                    track_count: Some(track_count), error: None,
                })
            }
            Err(error) => Ok(AnimationEntry {
                name: name.to_string(), path, duration: None, track_count: None,
                error: Some(error.to_string()),
            }),
        }
    }

    pub fn entries(&self) -> Result<Vec<AnimationEntry>> {
        if !self.directory.exists() { return Ok(Vec::new()); }
        if !self.directory.is_dir() { return Err(KeystoneError::invalid("animation library path is not a directory")); }
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.directory)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_file() && path.to_string_lossy().ends_with(ANIMATION_SUFFIX))
            .collect();
        paths.sort();
        let mut entries = Vec::new();
        for path in paths {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match validate_library_name(name) {
                Ok(_) => entries.push(self.entry(name)?),
                Err(error) => entries.push(AnimationEntry {
                    name: name.to_string(), path, duration: None, track_count: None,
                    error: Some(error.to_string()),
                }),
            }
        }
        Ok(entries)
    }

    pub fn describe(&self) -> Result<Vec<Value>> {
        Ok(self.entries()?.iter().map(AnimationEntry::describe).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Track;
    use crate::math3d::Vec3;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keystone_animlib_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn clip(name: &str) -> AnimationClip {
        AnimationClip::new(
            name,
            vec![("cube".to_string(), Track::vec(vec![0.0, 2.0], vec![Vec3::ZERO, Vec3::RIGHT]).unwrap())],
            vec![], vec![], vec![],
        ).unwrap()
    }

    #[test]
    fn save_load_delete_and_restore() {
        let dir = temp_dir();
        let library = AnimationLibrary::new(&dir);
        let entry = library.save("walk", &clip("walk")).unwrap();
        assert_eq!(entry.duration, Some(2.0));
        assert_eq!(entry.track_count, Some(1));
        assert_eq!(library.load("walk").unwrap().duration(), 2.0);
        assert!(library.save("walk", &clip("other")).is_err());
        assert_eq!(library.entries().unwrap().len(), 1);
        let deleted = library.delete("walk").unwrap();
        assert!(!deleted.exists());
        let trash = library.trash().unwrap();
        let name = trash[0]["trash"].as_str().unwrap();
        assert_eq!(library.restore(name).unwrap().name, "walk");
        assert_eq!(library.describe().unwrap().len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
