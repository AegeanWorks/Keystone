//! Deterministic production content cook pipeline: dependency graph, source
//! digests, incremental rebuild reports and bundled export.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Kind of authored source consumed by the cook graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Mesh,
    Texture,
    Animation,
    Scene,
}

impl AssetKind {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Mesh => "mesh", Self::Texture => "texture",
            Self::Animation => "animation", Self::Scene => "scene" }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "mesh" => Ok(Self::Mesh), "texture" => Ok(Self::Texture),
            "animation" => Ok(Self::Animation), "scene" => Ok(Self::Scene),
            other => Err(KeystoneError::invalid(format!("unknown asset kind: {other}"))),
        }
    }
}

/// One source-to-output cooking job.
#[derive(Debug, Clone, PartialEq)]
pub struct CookJob {
    pub id: String,
    pub kind: AssetKind,
    pub source: PathBuf,
    pub output: String,
}

impl CookJob {
    pub fn new(id: &str, kind: AssetKind, source: impl Into<PathBuf>,
        output: impl Into<String>) -> Result<Self> {
        if id.trim().is_empty() { return Err(KeystoneError::invalid("cook job id must be non-blank")); }
        let output = output.into();
        if output.trim().is_empty() { return Err(KeystoneError::invalid("cook output must be non-blank")); }
        Ok(Self { id: id.to_string(), kind, source: source.into(), output })
    }
}

/// Job graph where an edge means the first job depends on the second.
#[derive(Debug, Clone, PartialEq)]
pub struct DependencyGraph {
    jobs: BTreeSet<String>,
    edges: BTreeMap<String, BTreeSet<String>>,
}

impl DependencyGraph {
    pub fn new() -> Self { Self { jobs: BTreeSet::new(), edges: BTreeMap::new() } }

    pub fn add_job(&mut self, id: &str) {
        self.jobs.insert(id.to_string());
        self.edges.entry(id.to_string()).or_default();
    }

    pub fn add_dependency(&mut self, job: &str, dependency: &str) -> Result<()> {
        if !self.jobs.contains(job) || !self.jobs.contains(dependency) {
            return Err(KeystoneError::invalid("cook dependency names must be registered jobs"));
        }
        self.edges.get_mut(job).unwrap().insert(dependency.to_string());
        Ok(())
    }

    /// Stable topological order; fails on a dependency cycle.
    pub fn order(&self) -> Result<Vec<String>> {
        let mut remaining: BTreeMap<String, BTreeSet<String>> = self.edges.clone();
        let mut ready: BTreeSet<String> = remaining.iter()
            .filter(|(_, deps)| deps.is_empty()).map(|(id, _)| id.clone()).collect();
        let mut ordered = Vec::with_capacity(self.jobs.len());
        while let Some(id) = ready.pop_first() {
            remaining.remove(&id);
            ordered.push(id.clone());
            let dependents: Vec<String> = remaining.iter()
                .filter(|(_, deps)| deps.contains(&id)).map(|(name, _)| name.clone()).collect();
            for dependent in dependents {
                let deps = remaining.get_mut(&dependent).unwrap();
                deps.remove(&id);
                if deps.is_empty() { ready.insert(dependent); }
            }
        }
        if ordered.len() != self.jobs.len() {
            return Err(KeystoneError::invalid("cook dependency graph contains a cycle"));
        }
        Ok(ordered)
    }

    pub fn dependencies_of(&self, job: &str) -> Vec<String> {
        self.edges.get(job).map(|deps| deps.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn report(&self) -> Value {
        json!({"jobs": self.jobs.len(), "edges": self.edges.values().map(|d| d.len()).sum::<usize>()})
    }
}

/// SHA-256 digest rendered as lowercase hexadecimal.
pub fn digest_hex(bytes: &[u8]) -> String {
    crate::rng::sha256(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Id-to-digest map describing one completed cook.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentManifest {
    pub entries: BTreeMap<String, String>,
}

impl ContentManifest {
    pub fn new() -> Self { Self { entries: BTreeMap::new() } }

    pub fn get(&self, id: &str) -> Option<&str> {
        self.entries.get(id).map(String::as_str)
    }

    pub fn report(&self) -> Value {
        json!({"entries": self.entries.len(), "digests": self.entries})
    }
}

/// Incremental cook outcome.
#[derive(Debug, Clone, PartialEq)]
pub struct CookReport {
    pub rebuilt: Vec<String>,
    pub skipped: Vec<String>,
    pub manifest: ContentManifest,
}

impl CookReport {
    pub fn report(&self) -> Value {
        json!({
            "rebuilt": self.rebuilt, "skipped": self.skipped,
            "manifest": self.manifest.report(),
        })
    }
}

/// Cook every job, rebuilding changed sources and their dependents.
pub fn cook(
    jobs: &[CookJob], graph: &DependencyGraph, previous: Option<&ContentManifest>,
) -> Result<CookReport> {
    let order = graph.order()?;
    let mut rebuilt = Vec::new();
    let mut skipped = Vec::new();
    let mut manifest = ContentManifest::new();
    let mut rebuilt_set: BTreeSet<String> = BTreeSet::new();
    for id in order {
        let job = jobs.iter().find(|job| job.id == id)
            .ok_or_else(|| KeystoneError::invalid(format!("cook job missing from graph: {id}")))?;
        let bytes = std::fs::read(&job.source)?;
        let digest = digest_hex(&bytes);
        let changed = previous.map_or(true, |old| old.get(&id) != Some(digest.as_str()));
        let dependency_rebuilt = graph.dependencies_of(&id).iter()
            .any(|dependency| rebuilt_set.contains(dependency));
        if changed || dependency_rebuilt {
            rebuilt.push(id.clone());
            rebuilt_set.insert(id.clone());
        } else {
            skipped.push(id.clone());
        }
        manifest.entries.insert(id.clone(), digest);
    }
    Ok(CookReport { rebuilt, skipped, manifest })
}

/// Bundle cooked output bytes into a deterministic length-prefixed archive.
pub fn bundle(report: &CookReport, outputs: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    let mut out = b"KSCOOK1\n".to_vec();
    out.extend_from_slice(&(outputs.len() as u64).to_be_bytes());
    for (id, bytes) in outputs {
        let digest = report.manifest.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("cooked asset missing from manifest: {id}")))?;
        out.extend_from_slice(&(id.len() as u64).to_be_bytes());
        out.extend_from_slice(id.as_bytes());
        out.extend_from_slice(&(digest.len() as u64).to_be_bytes());
        out.extend_from_slice(digest.as_bytes());
        out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

/// A cooked asset loaded through the typed asset server.
#[derive(Debug, Clone, PartialEq)]
pub struct CookedAsset {
    pub id: String,
    pub bytes: Vec<u8>,
    pub digest: String,
}

impl CookedAsset {
    pub fn from_path(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        let id = path.file_name().and_then(|name| name.to_str()).unwrap_or("asset").to_string();
        let digest = digest_hex(&bytes);
        Ok(Self { id, bytes, digest })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_graph_orders_empty() {
        assert!(DependencyGraph::new().order().unwrap().is_empty());
    }

    #[test]
    fn bundle_header_is_stable() {
        let report = CookReport { rebuilt: Vec::new(), skipped: Vec::new(), manifest: ContentManifest::new() };
        assert!(bundle(&report, &BTreeMap::new()).unwrap().starts_with(b"KSCOOK1\n"));
    }
}
