//! Game-agnostic asset registry with stable ids, digests and dependencies.
//! Port of `keystone.assets`.

use crate::asset_io::{fingerprint, kind_from_suffix, load_asset, ASSET_KINDS, ReloadReport};
pub use crate::asset_io::AssetPayload;
use crate::content::{material_digest, mesh_digest};
use crate::error::{KeystoneError, Result};
use crate::rng::sha256;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn validate_id(id: &str) -> Result<()> {
    if id.trim().is_empty() || id != id.trim() {
        return Err(KeystoneError::invalid("asset id must be non-blank with no surrounding whitespace"));
    }
    Ok(())
}

fn validate_kind(kind: &str) -> Result<()> {
    if !ASSET_KINDS.contains(&kind) {
        return Err(KeystoneError::invalid(format!("asset kind must be one of {}", ASSET_KINDS.join(", "))));
    }
    Ok(())
}

fn validate_dependency(id: &str, dependency: &str) -> Result<()> {
    if dependency.trim().is_empty() || dependency != dependency.trim() {
        return Err(KeystoneError::invalid("dependency ids must be non-blank with no surrounding whitespace"));
    }
    if dependency == id { return Err(KeystoneError::invalid("an asset cannot depend on itself")); }
    Ok(())
}

fn digest(kind: &str, payload: &AssetPayload) -> Result<String> {
    let bytes = match payload {
        AssetPayload::Mesh(mesh) if kind == "mesh" => mesh_digest(mesh)?.into_bytes(),
        AssetPayload::Material(material) if kind == "material" => material_digest(material)?.into_bytes(),
        AssetPayload::Texture(texture) if kind == "texture" => {
            let mut data = Vec::new();
            data.extend_from_slice(&(texture.width as i64).to_le_bytes());
            data.extend_from_slice(&(texture.height as i64).to_le_bytes());
            data.extend_from_slice(texture.sha256().as_bytes());
            sha256(&data).iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes()
        }
        AssetPayload::Prefab(prefab) if kind == "prefab" => {
            let document = prefab.to_json();
            let text = serde_json::to_string(&document)?;
            sha256(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes()
        }
        other => return Err(KeystoneError::invalid(format!("payload is a {}, not a {kind}", other.kind()))),
    };
    let text = String::from_utf8(bytes).expect("hex digest is ASCII");
    if text.len() != 64 { return Err(KeystoneError::invalid("digest must be 64 hex characters")); }
    Ok(text)
}

/// One registered asset.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetRecord {
    pub id: String,
    pub kind: String,
    pub payload: AssetPayload,
    pub sha256: String,
    pub source: Option<PathBuf>,
    pub dependencies: Vec<String>,
}

impl AssetRecord {
    pub fn describe(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "sha256": self.sha256,
            "source": self.source.as_ref()
                .map(|p| json!(p.to_string_lossy().replace('\\', "/")))
                .unwrap_or(Value::Null),
            "dependencies": self.dependencies,
        })
    }
}

/// Caller-owned registry for meshes, materials, textures and prefabs.
#[derive(Debug, Default)]
pub struct AssetRegistry {
    records: BTreeMap<String, AssetRecord>,
    sources: BTreeMap<String, (PathBuf, String, (u128, u64))>,
}

impl AssetRegistry {
    pub fn new() -> Self { Self::default() }

    pub fn len(&self) -> usize { self.records.len() }
    pub fn is_empty(&self) -> bool { self.records.is_empty() }
    pub fn contains(&self, id: &str) -> bool { self.records.contains_key(id) }

    fn clean_dependencies(&self, id: &str, dependencies: &[String]) -> Result<Vec<String>> {
        let mut set = BTreeSet::new();
        for dependency in dependencies {
            validate_dependency(id, dependency)?;
            set.insert(dependency.clone());
        }
        Ok(set.into_iter().collect())
    }

    /// Register one asset, inferring its kind from the payload.
    pub fn register(
        &mut self, id: &str, payload: AssetPayload, kind: Option<&str>,
        source: Option<PathBuf>, dependencies: &[String], replace: bool,
    ) -> Result<AssetRecord> {
        validate_id(id)?;
        let inferred = payload.kind();
        if let Some(kind) = kind {
            validate_kind(kind)?;
            if kind != inferred { return Err(KeystoneError::invalid(format!("payload is a {inferred}, not a {kind}"))); }
        }
        if self.records.contains_key(id) && !replace {
            return Err(KeystoneError::invalid(format!("asset {id:?} is already registered; pass replace=true")));
        }
        let resolved = self.clean_dependencies(id, dependencies)?;
        let mut pending = resolved.clone();
        let mut seen = BTreeSet::new();
        while let Some(dependency) = pending.pop() {
            if dependency == id { return Err(KeystoneError::invalid(format!("asset {id:?} has a dependency cycle"))); }
            if !seen.insert(dependency.clone()) { continue; }
            if let Some(existing) = self.records.get(&dependency) {
                pending.extend(existing.dependencies.iter().cloned());
            }
        }
        let record = AssetRecord {
            id: id.to_string(), kind: inferred.to_string(), payload: payload.clone(),
            sha256: digest(inferred, &payload)?, source, dependencies: resolved,
        };
        self.records.insert(id.to_string(), record.clone());
        Ok(record)
    }

    /// Load a file and bind it for hot reload.
    pub fn register_file(
        &mut self, id: &str, path: impl AsRef<Path>, kind: Option<&str>, dependencies: &[String], replace: bool,
    ) -> Result<AssetRecord> {
        validate_id(id)?;
        if self.records.contains_key(id) && !replace {
            return Err(KeystoneError::invalid(format!("asset {id:?} is already registered; pass replace=true")));
        }
        let source_path = path.as_ref().to_path_buf();
        let kind = match kind { Some(kind) => { validate_kind(kind)?; kind.to_string() }, None => kind_from_suffix(&source_path)?.to_string() };
        let mark = fingerprint(&source_path)
            .ok_or_else(|| KeystoneError::invalid(format!("asset source {} does not exist", source_path.display())))?;
        let payload = load_asset(&kind, &source_path)?;
        let record = self.register(id, payload, Some(&kind), Some(source_path.clone()), dependencies, replace)?;
        self.sources.insert(id.to_string(), (source_path, kind, mark));
        Ok(record)
    }

    /// Re-read every changed source and report what happened.
    pub fn refresh(&mut self) -> ReloadReport {
        let mut report = ReloadReport { checked: self.sources.len(), ..ReloadReport::default() };
        let ids: Vec<String> = self.sources.keys().cloned().collect();
        for id in ids {
            let (path, kind, old_mark) = self.sources[&id].clone();
            let Some(mark) = fingerprint(&path) else { report.missing.push(id); continue; };
            if mark == old_mark { report.unchanged.push(id); continue; }
            match load_asset(&kind, &path) {
                Ok(payload) => {
                    let old = self.records.get(&id);
                    let old_digest = old.map(|record| record.sha256.clone()).unwrap_or_default();
                    let dependencies = old.map(|record| record.dependencies.clone()).unwrap_or_default();
                    if self.register(&id, payload, Some(&kind), Some(path.clone()), &dependencies, true).is_ok() {
                        let new_digest = self.records[&id].sha256.clone();
                        self.sources.insert(id.clone(), (path, kind, mark));
                        if new_digest == old_digest { report.unchanged.push(id); }
                        else { report.reloaded.push(id); }
                    } else {
                        report.failed.push((id, "re-register failed".to_string()));
                    }
                }
                Err(error) => report.failed.push((id, error.to_string())),
            }
        }
        report.reloaded.sort();
        report.unchanged.sort();
        report.failed.sort();
        report.missing.sort();
        report
    }

    pub fn get(&self, id: &str) -> Option<&AssetRecord> { self.records.get(id) }
    pub fn require(&self, id: &str) -> Result<&AssetRecord> {
        self.records.get(id).ok_or_else(|| KeystoneError::invalid(format!("asset {id:?} is not registered")))
    }
    pub fn remove(&mut self, id: &str) -> Result<AssetRecord> {
        let record = self.records.remove(id)
            .ok_or_else(|| KeystoneError::invalid(format!("asset {id:?} is not registered")))?;
        self.sources.remove(id);
        Ok(record)
    }
    pub fn clear(&mut self) { self.records.clear(); self.sources.clear(); }

    pub fn ids(&self, kind: Option<&str>) -> Result<Vec<String>> {
        if let Some(kind) = kind { validate_kind(kind)?; }
        Ok(self.records.iter()
            .filter(|(_, record)| kind.map(|k| record.kind == k).unwrap_or(true))
            .map(|(id, _)| id.clone()).collect())
    }

    pub fn find_by_digest(&self, sha256: &str) -> Vec<&AssetRecord> {
        self.records.values().filter(|record| record.sha256 == sha256).collect()
    }

    pub fn duplicates(&self) -> Vec<Vec<String>> {
        let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for (id, record) in &self.records {
            groups.entry((record.kind.clone(), record.sha256.clone())).or_default().push(id.clone());
        }
        groups.into_values().filter(|ids| ids.len() > 1).collect()
    }

    pub fn missing_dependencies(&self) -> Vec<(String, String)> {
        let mut missing = Vec::new();
        for (id, record) in &self.records {
            for dependency in &record.dependencies {
                if !self.records.contains_key(dependency) { missing.push((id.clone(), dependency.clone())); }
            }
        }
        missing.sort();
        missing
    }

    pub fn stats(&self) -> Value {
        let mut counts = serde_json::Map::new();
        for kind in ASSET_KINDS { counts.insert(kind.to_string(), json!(0)); }
        for record in self.records.values() {
            counts.insert(record.kind.clone(), json!(counts.get(&record.kind).and_then(Value::as_u64).unwrap_or(0) + 1));
        }
        json!({"total": self.records.len(), "kinds": counts})
    }

    pub fn describe(&self) -> Value {
        let mut assets: Vec<Value> = self.records.values().map(AssetRecord::describe).collect();
        assets.sort_by(|a, b| a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or("")));
        let mut sources: Vec<Value> = self.sources.iter().map(|(id, (path, kind, mark))| json!({
            "id": id,
            "path": path.to_string_lossy().replace('\\', "/"),
            "kind": kind,
            "fingerprint": [mark.0, mark.1],
        })).collect();
        sources.sort_by(|a, b| a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or("")));
        json!({"schema": 1, "stats": self.stats(), "assets": assets, "sources": sources})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;
    use crate::texture::TextureData;

    #[test]
    fn register_query_and_duplicates() {
        let mut registry = AssetRegistry::new();
        let a = registry.register("a", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).unwrap();
        let b = registry.register("b", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).unwrap();
        assert_eq!(a.sha256, b.sha256);
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.duplicates(), vec![vec!["a".to_string(), "b".to_string()]]);
        assert_eq!(registry.find_by_digest(&a.sha256).len(), 2);
        assert_eq!(registry.ids(Some("mesh")).unwrap().len(), 2);
        assert_eq!(registry.stats()["total"], 2);
        assert!(registry.register("a", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).is_err());
        assert!(registry.register("c", AssetPayload::Texture(TextureData::checker(4, [0.1; 3], [0.2; 3], 1, "t").unwrap()), None, None, &[], false).is_ok());
        assert_eq!(registry.describe()["schema"], 1);
    }

    #[test]
    fn dependencies_and_validation() {
        let mut registry = AssetRegistry::new();
        registry.register("a", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &["b".to_string()], false).unwrap();
        assert_eq!(registry.missing_dependencies(), vec![("a".to_string(), "b".to_string())]);
        assert!(registry.register("a", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &["a".to_string()], false).is_err());
        assert!(registry.register(" bad ", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).is_err());
        assert!(registry.register("x", AssetPayload::Mesh(primitives::cube(1.0).unwrap()), None, None, &[], false).is_ok());
        assert!(registry.remove("x").is_ok());
        assert!(registry.require("missing").is_err());
        registry.clear();
        assert!(registry.is_empty());
    }
}
