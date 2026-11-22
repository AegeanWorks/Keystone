//! File-backed animation state machine libraries.
//! Port of `keystone.state_machine_library`.

use crate::animation_state::AnimationStateMachine;
use crate::error::{KeystoneError, Result};
use crate::library_trash::{move_to_trash, restore_from_trash, trash_entries};
use crate::persistence::{read_json, write_json_atomic};
use crate::prefab_library::validate_library_name;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const STATE_MACHINE_SUFFIX: &str = ".kstate";

#[derive(Debug, Clone, PartialEq)]
pub struct StateMachineEntry {
    pub name: String,
    pub path: PathBuf,
    pub state_count: Option<usize>,
    pub error: Option<String>,
}

impl StateMachineEntry {
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "state_count": self.state_count,
            "source": self.path.to_string_lossy().replace('\\', "/"),
            "error": self.error,
        })
    }
}

/// Discover, save and load `.kstate` files in one directory.
pub struct StateMachineLibrary {
    pub directory: PathBuf,
}

impl StateMachineLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self { directory: directory.as_ref().to_path_buf() }
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf> {
        Ok(self.directory.join(format!("{}{}", validate_library_name(name)?, STATE_MACHINE_SUFFIX)))
    }

    pub fn save(&self, name: &str, machine: &AnimationStateMachine) -> Result<StateMachineEntry> {
        let selected = validate_library_name(name)?;
        let path = self.path_for(&selected)?;
        if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
        write_json_atomic(&path, &machine.to_json(), false)?;
        Ok(StateMachineEntry { name: selected, path, state_count: Some(machine.states.len()), error: None })
    }

    pub fn load(&self, name: &str) -> Result<AnimationStateMachine> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved state machine {name:?}"))); }
        AnimationStateMachine::from_json(&read_json(&path)?)
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<StateMachineEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return self.entry(old); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved state machine {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("state machine {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        fs::remove_file(&old_path)?;
        self.entry(new)
    }

    pub fn delete(&self, name: &str) -> Result<PathBuf> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved state machine {name:?}"))); }
        move_to_trash(&path, STATE_MACHINE_SUFFIX)?;
        Ok(path)
    }

    pub fn trash(&self) -> Result<Vec<Value>> { trash_entries(&self.directory, STATE_MACHINE_SUFFIX) }

    pub fn restore(&self, trash_name: &str) -> Result<StateMachineEntry> {
        let path = restore_from_trash(&self.directory, trash_name, STATE_MACHINE_SUFFIX, validate_library_name)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        self.entry(name)
    }

    pub fn entry(&self, name: &str) -> Result<StateMachineEntry> {
        let path = self.path_for(name)?;
        match self.load(name) {
            Ok(machine) => Ok(StateMachineEntry {
                name: name.to_string(), path, state_count: Some(machine.states.len()), error: None,
            }),
            Err(error) => Ok(StateMachineEntry {
                name: name.to_string(), path, state_count: None, error: Some(error.to_string()),
            }),
        }
    }

    pub fn entries(&self) -> Result<Vec<StateMachineEntry>> {
        if !self.directory.exists() { return Ok(Vec::new()); }
        if !self.directory.is_dir() { return Err(KeystoneError::invalid("state machine library path is not a directory")); }
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.directory)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.to_string_lossy().ends_with(STATE_MACHINE_SUFFIX))
            .collect();
        paths.sort();
        let mut entries = Vec::new();
        for path in paths {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match validate_library_name(name) {
                Ok(_) => entries.push(self.entry(name)?),
                Err(error) => entries.push(StateMachineEntry {
                    name: name.to_string(), path, state_count: None, error: Some(error.to_string()),
                }),
            }
        }
        Ok(entries)
    }

    pub fn describe(&self) -> Result<Vec<Value>> {
        Ok(self.entries()?.iter().map(StateMachineEntry::describe).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{AnimationClip, Track};
    use crate::animation_state::{AnimationState, AnimationStateMachine};
    use crate::math3d::Vec3;

    fn machine() -> AnimationStateMachine {
        let clip = AnimationClip::new(
            "idle",
            vec![("n".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::RIGHT]).unwrap())],
            vec![], vec![], vec![],
        ).unwrap();
        let state = AnimationState::new("idle", clip).unwrap();
        AnimationStateMachine::new(vec![state], vec![], Default::default(), None).unwrap()
    }

    #[test]
    fn saves_and_lists_machines() {
        let dir = std::env::temp_dir().join(format!("keystone_statelib_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let library = StateMachineLibrary::new(&dir);
        let entry = library.save("walk", &machine()).unwrap();
        assert_eq!(entry.state_count, Some(1));
        assert_eq!(library.load("walk").unwrap().states.len(), 1);
        assert_eq!(library.rename("walk", "run").unwrap().name, "run");
        assert_eq!(library.describe().unwrap().len(), 1);
        let path = library.delete("run").unwrap();
        assert!(!path.exists());
        let trash = library.trash().unwrap();
        let name = trash[0]["trash"].as_str().unwrap();
        assert_eq!(library.restore(name).unwrap().name, "run");
        fs::remove_dir_all(&dir).unwrap();
    }
}
