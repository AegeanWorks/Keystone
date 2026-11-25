//! File-backed material libraries (port of `keystone.material_library`).

use crate::error::{KeystoneError, Result};
use crate::geometry::Material;
use crate::library_trash::{move_to_trash, restore_from_trash, trash_entries};
use crate::math3d::Vec3;
use crate::persistence::{read_json, write_json_atomic};
use crate::prefab_library::validate_library_name;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const MATERIAL_SUFFIX: &str = ".kmaterial";
pub const MATERIAL_SCHEMA_VERSION: i32 = 1;

fn vec3(value: Option<&Value>, label: &str) -> Result<Vec3> {
    match value {
        None => Ok(Vec3::ZERO),
        Some(Value::Array(items)) if items.len() == 3 => {
            let values: Result<Vec<f64>> = items.iter().map(|v| v.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| KeystoneError::invalid(format!("material {label} must be finite")))).collect();
            let v = values?;
            Ok(Vec3::new(v[0], v[1], v[2]))
        }
        _ => Err(KeystoneError::invalid(format!("material {label} must contain three numbers"))),
    }
}

fn number(value: Option<&Value>, label: &str, default: f64) -> Result<f64> {
    match value {
        None => Ok(default),
        Some(Value::Number(n)) => n.as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| KeystoneError::invalid(format!("material {label} must be finite"))),
        _ => Err(KeystoneError::invalid(format!("material {label} must be a number"))),
    }
}

/// Build a validated Material from a JSON-safe document.
pub fn material_from_document(data: &Value) -> Result<Material> {
    let obj = data.as_object().ok_or_else(|| KeystoneError::invalid("material document must be a JSON object"))?;
    let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(MATERIAL_SCHEMA_VERSION as i64);
    if schema != MATERIAL_SCHEMA_VERSION as i64 {
        return Err(KeystoneError::invalid(format!("unsupported material schema {schema}")));
    }
    let allowed = ["schema", "name", "color", "specular", "shininess", "checker_scale", "metallic", "roughness", "emissive", "opacity", "texture"];
    if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(KeystoneError::invalid(format!("material has unknown keys: {key}")));
    }
    Material::new(
        vec3(obj.get("color"), "color")?.require_finite("material color")?,
        number(obj.get("specular"), "specular", 0.35)?,
        number(obj.get("shininess"), "shininess", 32.0)?,
        number(obj.get("checker_scale"), "checker_scale", 0.0)?,
        number(obj.get("metallic"), "metallic", 0.0)?,
        number(obj.get("roughness"), "roughness", 0.7)?,
        vec3(obj.get("emissive"), "emissive")?.require_finite("material emissive")?,
    )?.with_opacity(number(obj.get("opacity"), "opacity", 1.0)?)
}

/// Return a JSON-safe material document.
pub fn material_to_document(name: &str, material: &Material) -> Value {
    let mut document = json!({
        "schema": MATERIAL_SCHEMA_VERSION,
        "name": name,
        "color": material.color.as_array(),
        "specular": material.specular,
        "shininess": material.shininess,
        "checker_scale": material.checker_scale,
        "metallic": material.metallic,
        "roughness": material.roughness,
        "emissive": material.emissive.as_array(),
        "texture": Value::Null,
    });
    if material.opacity != 1.0 {
        document["opacity"] = json!(material.opacity);
    }
    document
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaterialEntry {
    pub name: String,
    pub path: PathBuf,
    pub color: Option<Vec3>,
    pub metallic: Option<f64>,
    pub roughness: Option<f64>,
    pub emissive: Option<Vec3>,
    pub opacity: Option<f64>,
    pub error: Option<String>,
}

impl MaterialEntry {
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "source": self.path.to_string_lossy().replace('\\', "/"),
            "color": self.color.map(|v| json!(v.as_array())).unwrap_or(Value::Null),
            "metallic": self.metallic,
            "roughness": self.roughness,
            "emissive": self.emissive.map(|v| json!(v.as_array())).unwrap_or(Value::Null),
            "opacity": self.opacity,
            "texture": Value::Null,
            "error": self.error,
        })
    }
}

/// Discover, save and load `.kmaterial` files in one directory.
pub struct MaterialLibrary {
    pub directory: PathBuf,
}

impl MaterialLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self { directory: directory.as_ref().to_path_buf() }
    }

    pub fn asset_id(&self, name: &str) -> Result<String> {
        Ok(format!("material.{}", validate_library_name(name)?))
    }

    pub fn path_for(&self, name: &str) -> Result<PathBuf> {
        Ok(self.directory.join(format!("{}{}", validate_library_name(name)?, MATERIAL_SUFFIX)))
    }

    pub fn save(&self, name: &str, material: &Material) -> Result<MaterialEntry> {
        let selected = validate_library_name(name)?;
        let path = self.path_for(&selected)?;
        if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
        write_json_atomic(&path, &material_to_document(&selected, material), false)?;
        self.entry(&selected)
    }

    pub fn load(&self, name: &str) -> Result<Material> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved material {name:?}"))); }
        material_from_document(&read_json(&path)?)
    }

    pub fn rename(&self, old: &str, new: &str) -> Result<MaterialEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return self.entry(old); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved material {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("material {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        fs::remove_file(&old_path)?;
        self.entry(new)
    }

    pub fn duplicate(&self, old: &str, new: &str) -> Result<MaterialEntry> {
        let old_path = self.path_for(old)?;
        let new_path = self.path_for(new)?;
        if old == new { return Err(KeystoneError::invalid("duplicate target must differ from the source")); }
        if !old_path.is_file() { return Err(KeystoneError::invalid(format!("no saved material {old:?}"))); }
        if new_path.exists() { return Err(KeystoneError::invalid(format!("material {new:?} already exists"))); }
        let mut data = read_json(&old_path)?;
        data.as_object_mut().unwrap().insert("name".to_string(), json!(new));
        write_json_atomic(&new_path, &data, false)?;
        self.entry(new)
    }

    pub fn delete(&self, name: &str) -> Result<PathBuf> {
        let path = self.path_for(name)?;
        if !path.is_file() { return Err(KeystoneError::invalid(format!("no saved material {name:?}"))); }
        move_to_trash(&path, MATERIAL_SUFFIX)?;
        Ok(path)
    }

    pub fn trash(&self) -> Result<Vec<Value>> { trash_entries(&self.directory, MATERIAL_SUFFIX) }

    pub fn restore(&self, trash_name: &str) -> Result<MaterialEntry> {
        let path = restore_from_trash(&self.directory, trash_name, MATERIAL_SUFFIX, validate_library_name)?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        self.entry(name)
    }

    pub fn entry(&self, name: &str) -> Result<MaterialEntry> {
        let path = self.path_for(name)?;
        match self.load(name) {
            Ok(material) => Ok(MaterialEntry {
                name: name.to_string(), path, color: Some(material.color),
                metallic: Some(material.metallic), roughness: Some(material.roughness),
                emissive: Some(material.emissive), opacity: Some(material.opacity), error: None,
            }),
            Err(error) => Ok(MaterialEntry {
                name: name.to_string(), path, color: None, metallic: None,
                roughness: None, emissive: None, opacity: None, error: Some(error.to_string()),
            }),
        }
    }

    pub fn entries(&self) -> Result<Vec<MaterialEntry>> {
        if !self.directory.exists() { return Ok(Vec::new()); }
        if !self.directory.is_dir() { return Err(KeystoneError::invalid("material library path is not a directory")); }
        let mut paths: Vec<PathBuf> = fs::read_dir(&self.directory)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.to_string_lossy().ends_with(MATERIAL_SUFFIX))
            .collect();
        paths.sort();
        let mut entries = Vec::new();
        for path in paths {
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match validate_library_name(name) {
                Ok(_) => entries.push(self.entry(name)?),
                Err(error) => entries.push(MaterialEntry {
                    name: name.to_string(), path, color: None, metallic: None,
                    roughness: None, emissive: None, opacity: None, error: Some(error.to_string()),
                }),
            }
        }
        Ok(entries)
    }

    pub fn describe(&self) -> Result<Vec<Value>> {
        Ok(self.entries()?.iter().map(MaterialEntry::describe).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keystone_matlib_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn document_round_trip_and_library() {
        let material = Material::new(
            Vec3::new(0.8, 0.4, 0.2), 0.5, 64.0, 0.0, 0.1, 0.6, Vec3::ZERO,
        ).unwrap();
        let doc = material_to_document("brick", &material);
        assert_eq!(material_from_document(&doc).unwrap(), material);
        assert!(material_from_document(&json!({"schema": 9})).is_err());

        let dir = temp_dir();
        let library = MaterialLibrary::new(&dir);
        let entry = library.save("brick", &material).unwrap();
        assert_eq!(entry.metallic, Some(0.1));
        assert_eq!(library.asset_id("brick").unwrap(), "material.brick");
        assert_eq!(library.load("brick").unwrap(), material);
        assert_eq!(library.rename("brick", "stone").unwrap().name, "stone");
        assert_eq!(library.duplicate("stone", "tile").unwrap().roughness, Some(0.6));
        let deleted = library.delete("tile").unwrap();
        assert!(!deleted.exists());
        let trash = library.trash().unwrap();
        let name = trash[0]["trash"].as_str().unwrap();
        assert_eq!(library.restore(name).unwrap().name, "tile");
        assert_eq!(library.describe().unwrap().len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
