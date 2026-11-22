//! File-backed prefab libraries for editors, tools and AI clients.
//! Port of `keystone.prefab_library`.

use crate::error::{KeystoneError, Result};
use crate::library_trash::{move_to_trash, restore_from_trash, trash_entries};
use crate::persistence::{read_json, write_json_atomic};
use crate::prefab::Prefab;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const PREFAB_SUFFIX: &str = ".kprefab";

/// Validate a portable library name that cannot escape its directory.
pub fn validate_library_name(name: &str) -> Result<String> {
    if name.trim().is_empty() { return Err(KeystoneError::invalid("library name must be a non-blank string")); }
    if name != name.trim() {
        return Err(KeystoneError::invalid("library name may contain letters, digits, '.', '_' and '-' only"));
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    let valid_first = first.is_ascii_alphanumeric();
    let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-');
    if !valid_first || !valid_rest {
        return Err(KeystoneError::invalid("library name may contain letters, digits, '.', '_' and '-' only"));
    }
    Ok(name.to_string())
}

/// One library file and its loaded summary, or why it could not load.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefabEntry {
    pub name: String,
    pub path: PathBuf,
    pub node_count: Option<usize>,
    pub error: Option<String>,
}

impl PrefabEntry {
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "node_count": self.node_count,
            "source": self.path.to_string_lossy().replace('\\', "/"),
            "error": self.error,
        })
    }
}

/// Discover, save and load `.kprefab` files in one directory.
pub struct PrefabLibrary {
    pub directory: PathBuf,
}

impl PrefabLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self { directory: directory.as_ref().to_path_buf() }
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf> {
        Ok(self.directory.join(format!("{}{}", validate_library_name(name)?, PREFAB_SUFFIX)))
    }

    pub fn save(&self, name: &str, prefab: &Prefab) -> Result<PrefabEntry> {
        let selected = validate_library_name(name)?;
        if prefab.name != selected {
            return Err(KeystoneError::invalid(format!(
                "prefab name {:?} does not match library name {selected:?}", prefab.name
            )));
        }
        let path = self.path_for(&selected)?;
        prefab.save(&path)?;
        Ok(PrefabEntry { name: selected, path, node_count: Some(prefab.node_count()), error: None })
    }

    pub fn load(&self, name: &str) -> Result<Prefab> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved prefab {name:?} in {}", self.directory.display()))); }
        Prefab::load(&path).map_err(|error| {
            KeystoneError::invalid(format!("could not load prefab {name:?}: {error}"))
        })
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<PrefabEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return self.entry(old); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved prefab {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("prefab {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        let obj = data.as_object_mut().ok_or_else(|| KeystoneError::invalid("prefab must be a JSON object"))?;
        obj.insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        fs::remove_file(&old_path)?;
        self.entry(new)
    }

    pub fn duplicate(&self, old: &str, new: &str) -> Result<PrefabEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return Err(KeystoneError::invalid("duplicate target must differ from the source")); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved prefab {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("prefab {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        let obj = data.as_object_mut().ok_or_else(|| KeystoneError::invalid("prefab must be a JSON object"))?;
        obj.insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        self.entry(new)
    }

    pub fn delete(&self, name: &str) -> Result<PathBuf> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved prefab {name:?}"))); }
        move_to_trash(&path, PREFAB_SUFFIX)?;
        Ok(path)
    }

    pub fn trash(&self) -> Result<Vec<Value>> { trash_entries(&self.directory, PREFAB_SUFFIX) }

    pub fn restore(&self, trash_name: &str) -> Result<PrefabEntry> {
        let path = restore_from_trash(&self.directory, trash_name, PREFAB_SUFFIX, validate_library_name)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        self.entry(name)
    }

    pub fn entry(&self, name: &str) -> Result<PrefabEntry> {
        let path = self.path_for(name)?;
        match self.load(name) {
            Ok(prefab) => Ok(PrefabEntry { name: name.to_string(), path, node_count: Some(prefab.node_count()), error: None }),
            Err(error) => Ok(PrefabEntry { name: name.to_string(), path, node_count: None, error: Some(error.to_string()) }),
        }
    }

    pub fn entries(&self) -> Result<Vec<PrefabEntry>> {
        if !self.directory.exists() { return Ok(Vec::new()); }
        if !self.directory.is_dir() { return Err(KeystoneError::invalid("prefab library path is not a directory")); }
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.directory)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_file() && path.to_string_lossy().ends_with(PREFAB_SUFFIX))
            .collect();
        paths.sort();
        let mut entries = Vec::new();
        for path in paths {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match validate_library_name(name) {
                Ok(_) => entries.push(self.entry(name)?),
                Err(error) => entries.push(PrefabEntry {
                    name: name.to_string(), path, node_count: None, error: Some(error.to_string()),
                }),
            }
        }
        Ok(entries)
    }

    pub fn describe(&self) -> Result<Vec<Value>> {
        Ok(self.entries()?.iter().map(PrefabEntry::describe).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Node;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keystone_prefablib_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn name_validation() {
        assert_eq!(validate_library_name("crate-01.v2").unwrap(), "crate-01.v2");
        assert!(validate_library_name("../escape").is_err());
        assert!(validate_library_name("a b").is_err());
        assert!(validate_library_name("").is_err());
    }

    #[test]
    fn save_load_rename_duplicate_delete_restore() {
        let dir = temp_dir();
        let library = PrefabLibrary::new(&dir);
        let mut root = Node::new("root").with_id("r").unwrap();
        root.add_child(Node::new("child").with_id("c").unwrap()).unwrap();
        let prefab = Prefab::from_node(&root, Some("crate")).unwrap();
        let entry = library.save("crate", &prefab).unwrap();
        assert_eq!(entry.node_count, Some(2));
        assert!(library.load("crate").is_ok());
        assert_eq!(library.entries().unwrap().len(), 1);
        assert_eq!(library.rename("crate", "box").unwrap().name, "box");
        assert!(library.load("crate").is_err());
        assert_eq!(library.duplicate("box", "barrel").unwrap().node_count, Some(2));
        let deleted = library.delete("barrel").unwrap();
        assert!(!deleted.exists());
        let trash = library.trash().unwrap();
        assert_eq!(trash.len(), 1);
        let trash_name = trash[0]["trash"].as_str().unwrap();
        assert_eq!(library.restore(trash_name).unwrap().name, "barrel");
        assert_eq!(library.describe().unwrap().len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
