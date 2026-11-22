//! File-backed scene libraries (port of `keystone.scene_library`).

use crate::error::{KeystoneError, Result};
use crate::library_trash::{move_to_trash, restore_from_trash, trash_entries};
use crate::persistence::{read_json, write_json_atomic};
use crate::prefab_library::validate_library_name;
use crate::scene::Scene;
use crate::scene_snapshot::{restore_scene, scene_from_dict, scene_to_dict, ComponentTypes};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const SCENE_SUFFIX: &str = ".kscene";

#[derive(Debug, Clone, PartialEq)]
pub struct SceneEntry {
    pub name: String,
    pub path: PathBuf,
    pub node_count: Option<usize>,
    pub error: Option<String>,
}

impl SceneEntry {
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "node_count": self.node_count,
            "source": self.path.to_string_lossy().replace('\\', "/"),
            "error": self.error,
        })
    }
}

fn node_count(scene: &Scene) -> usize {
    let mut nodes = Vec::new();
    scene.root.traverse(&mut nodes);
    nodes.len().saturating_sub(1)
}

/// Discover, save, load and restore `.kscene` files in one directory.
pub struct SceneLibrary {
    pub directory: PathBuf,
}

impl SceneLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self { directory: directory.as_ref().to_path_buf() }
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf> {
        Ok(self.directory.join(format!("{}{}", validate_library_name(name)?, SCENE_SUFFIX)))
    }

    pub fn save(&self, name: &str, scene: &Scene) -> Result<SceneEntry> {
        let selected = validate_library_name(name)?;
        let mut document = scene_to_dict(scene)?;
        let obj = document.as_object_mut().unwrap();
        obj.insert("name".to_string(), json!(selected));
        let path = self.path_for(&selected)?;
        write_json_atomic(&path, &document, false)?;
        Ok(SceneEntry { name: selected, path, node_count: Some(node_count(scene)), error: None })
    }

    pub fn document(&self, name: &str) -> Result<Value> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved scene {name:?}"))); }
        let data = read_json(&path)?;
        if !data.is_object() { return Err(KeystoneError::invalid("scene must be a JSON object")); }
        if let Some(Value::String(stored)) = data.get("name") {
            if stored != name { return Err(KeystoneError::invalid(format!("scene {name:?} names a different entry"))); }
        }
        Ok(data)
    }

    pub fn load(&self, name: &str, component_types: Option<&ComponentTypes>) -> Result<Scene> {
        scene_from_dict(&self.document(name)?, component_types)
    }

    pub fn load_into(
        &self, name: &str, scene: &mut Scene, component_types: Option<&ComponentTypes>,
    ) -> Result<()> {
        restore_scene(scene, &self.document(name)?, component_types)
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<SceneEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return self.entry(old); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved scene {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("scene {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        fs::remove_file(&old_path)?;
        self.entry(new)
    }

    pub fn duplicate(&self, old: &str, new: &str) -> Result<SceneEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return Err(KeystoneError::invalid("duplicate target must differ from the source")); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved scene {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("scene {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        self.entry(new)
    }

    pub fn delete(&self, name: &str) -> Result<PathBuf> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved scene {name:?}"))); }
        move_to_trash(&path, SCENE_SUFFIX)?;
        Ok(path)
    }

    pub fn trash(&self) -> Result<Vec<Value>> { trash_entries(&self.directory, SCENE_SUFFIX) }

    pub fn restore(&self, trash_name: &str) -> Result<SceneEntry> {
        let path = restore_from_trash(&self.directory, trash_name, SCENE_SUFFIX, validate_library_name)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        self.entry(name)
    }

    pub fn entry(&self, name: &str) -> Result<SceneEntry> {
        let path = self.path_for(name)?;
        match self.load(name, None) {
            Ok(scene) => Ok(SceneEntry { name: name.to_string(), path, node_count: Some(node_count(&scene)), error: None }),
            Err(error) => Ok(SceneEntry { name: name.to_string(), path, node_count: None, error: Some(error.to_string()) }),
        }
    }

    pub fn entries(&self) -> Result<Vec<SceneEntry>> {
        if !self.directory.exists() { return Ok(Vec::new()); }
        if !self.directory.is_dir() { return Err(KeystoneError::invalid("scene library path is not a directory")); }
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.directory)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_file() && path.to_string_lossy().ends_with(SCENE_SUFFIX))
            .collect();
        paths.sort();
        let mut entries = Vec::new();
        for path in paths {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match validate_library_name(name) {
                Ok(_) => entries.push(self.entry(name)?),
                Err(error) => entries.push(SceneEntry {
                    name: name.to_string(), path, node_count: None, error: Some(error.to_string()),
                }),
            }
        }
        Ok(entries)
    }

    pub fn describe(&self) -> Result<Vec<Value>> {
        Ok(self.entries()?.iter().map(SceneEntry::describe).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Node;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keystone_scenelib_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn save_load_rename_duplicate_delete_restore() {
        let dir = temp_dir();
        let library = SceneLibrary::new(&dir);
        let mut scene = Scene::new("demo");
        scene.add(Node::new("cube").with_id("cube-1").unwrap()).unwrap();
        let entry = library.save("main", &scene).unwrap();
        assert_eq!(entry.node_count, Some(1));
        assert_eq!(library.load("main", None).unwrap().nodes().len(), 2);
        let mut target = Scene::new("target");
        library.load_into("main", &mut target, None).unwrap();
        assert!(target.find("cube-1").is_some());
        assert_eq!(library.rename("main", "level").unwrap().name, "level");
        assert_eq!(library.duplicate("level", "copy").unwrap().node_count, Some(1));
        let deleted = library.delete("copy").unwrap();
        assert!(!deleted.exists());
        let trash = library.trash().unwrap();
        let trash_name = trash[0]["trash"].as_str().unwrap();
        assert_eq!(library.restore(trash_name).unwrap().name, "copy");
        assert_eq!(library.describe().unwrap().len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
