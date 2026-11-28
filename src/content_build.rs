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

/// Supported deterministic cook targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    Web,
}

impl Platform {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Windows => "windows", Self::Linux => "linux", Self::Web => "web" }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "windows" => Ok(Self::Windows), "linux" => Ok(Self::Linux), "web" => Ok(Self::Web),
            other => Err(KeystoneError::invalid(format!("unknown platform: {other}"))),
        }
    }

    fn launcher(&self) -> &'static str {
        match self { Self::Windows => "run.exe", Self::Linux => "./run", Self::Web => "index.html" }
    }
}

/// Named platform target and the logical files it packages.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformTarget {
    pub name: String,
    pub platform: Platform,
    pub files: Vec<String>,
}

impl PlatformTarget {
    pub fn new(name: &str, platform: Platform, files: Vec<String>) -> Result<Self> {
        if name.trim().is_empty() || files.is_empty() {
            return Err(KeystoneError::invalid("platform target needs a name and files"));
        }
        if files.iter().any(|file| file.trim().is_empty()) {
            return Err(KeystoneError::invalid("platform target file names must be non-blank"));
        }
        Ok(Self { name: name.to_string(), platform, files })
    }
}

/// One packaged file with its platform path and digest.
#[derive(Debug, Clone, PartialEq)]
pub struct PackagedFile {
    pub path: String,
    pub bytes: Vec<u8>,
    pub digest: String,
}

/// A deterministic platform package with manifest and binary payload.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformPackage {
    pub label: String,
    pub platform: Platform,
    pub files: Vec<PackagedFile>,
    pub manifest: Value,
    pub bytes: Vec<u8>,
}

impl PlatformPackage {
    pub fn report(&self) -> Value {
        json!({
            "label": self.label, "platform": self.platform.as_str(),
            "launcher": self.platform.launcher(),
            "files": self.files.len(), "bytes": self.bytes.len(),
        })
    }
}

/// Package cooked sources for one platform into deterministic bytes.
pub fn package_for_platform(
    target: &PlatformTarget, sources: &BTreeMap<String, Vec<u8>>, label: &str,
) -> Result<PlatformPackage> {
    if label.trim().is_empty() { return Err(KeystoneError::invalid("package label must be non-blank")); }
    let mut names = target.files.clone();
    names.sort();
    names.dedup();
    let mut files = Vec::with_capacity(names.len() + 1);
    for name in &names {
        let bytes = sources.get(name)
            .ok_or_else(|| KeystoneError::invalid(format!("platform target file is missing: {name}")))?;
        let path = if target.platform == Platform::Windows {
            name.replace('/', "\\")
        } else { name.clone() };
        files.push(PackagedFile { path, bytes: bytes.clone(), digest: digest_hex(bytes) });
    }
    let launcher = crate::platform_launch::build_launcher(target.platform, label)?;
    files.push(PackagedFile {
        path: launcher.path.clone(), bytes: launcher.bytes.clone(), digest: launcher.sha256.clone(),
    });
    let native = match target.platform {
        Platform::Windows => Some(crate::native_binary::build_native_launcher(
            crate::native_binary::NativeFormat::Pe, label)?),
        Platform::Linux => Some(crate::native_binary::build_native_launcher(
            crate::native_binary::NativeFormat::Elf, label)?),
        Platform::Web => None,
    };
    let native_sha256 = if let Some(binary) = &native {
        files.push(PackagedFile {
            path: binary.file_name.clone(), bytes: binary.bytes.clone(),
            digest: binary.sha256.clone(),
        });
        Some(binary.sha256.clone())
    } else { None };
    let manifest = json!({
        "schema": 1, "label": label, "target": target.name,
        "platform": target.platform.as_str(), "launcher": target.platform.launcher(),
        "launcher_payload": launcher.path, "launcher_sha256": launcher.sha256,
        "native_sha256": native_sha256,
        "files": files.iter().map(|file| json!({
            "path": file.path, "digest": file.digest, "bytes": file.bytes.len(),
        })).collect::<Vec<_>>(),
    });
    let manifest_bytes = manifest.to_string().into_bytes();
    let mut out = b"KSPKG1\n".to_vec();
    out.extend_from_slice(target.platform.as_str().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(label.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(&(files.len() as u32).to_be_bytes());
    for file in &files {
        out.extend_from_slice(&(file.path.len() as u32).to_be_bytes());
        out.extend_from_slice(file.path.as_bytes());
        out.extend_from_slice(&(file.digest.len() as u32).to_be_bytes());
        out.extend_from_slice(file.digest.as_bytes());
        out.extend_from_slice(&(file.bytes.len() as u64).to_be_bytes());
        out.extend_from_slice(&file.bytes);
    }
    out.extend_from_slice(&(manifest_bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(&manifest_bytes);
    Ok(PlatformPackage { label: label.to_string(), platform: target.platform, files, manifest, bytes: out })
}

/// Verify the launcher payload embedded in a platform package.
pub fn verify_package_launch(package: &PlatformPackage) -> Result<Value> {
    let launcher = crate::platform_launch::build_launcher(package.platform, &package.label)?;
    let payload = package.files.iter().find(|file| file.path == launcher.path)
        .ok_or_else(|| KeystoneError::invalid("package lacks its launcher payload"))?;
    crate::platform_launch::verify_launcher(&crate::platform_launch::LaunchArtifact {
        platform: package.platform, path: payload.path.clone(),
        bytes: payload.bytes.clone(), sha256: payload.digest.clone(),
    })
}

/// Verify the native executable embedded in a platform package.
pub fn verify_package_native(package: &PlatformPackage) -> Result<Value> {
    let format = match package.platform {
        Platform::Windows => crate::native_binary::NativeFormat::Pe,
        Platform::Linux => crate::native_binary::NativeFormat::Elf,
        Platform::Web => return Err(KeystoneError::invalid("web packages have no native executable")),
    };
    let expected = crate::native_binary::build_native_launcher(format, &package.label)?;
    let payload = package.files.iter().find(|file| file.path == expected.file_name)
        .ok_or_else(|| KeystoneError::invalid("package lacks its native executable"))?;
    crate::native_binary::verify_native(&crate::native_binary::NativeLauncher {
        label: package.label.clone(), format, file_name: payload.path.clone(),
        bytes: payload.bytes.clone(), sha256: payload.digest.clone(),
    })
}

/// Write a package's files, manifest and binary payload into an output directory.
pub fn write_package(
    package: &PlatformPackage, out_dir: impl AsRef<Path>,
) -> Result<Value> {
    let root = out_dir.as_ref();
    std::fs::create_dir_all(root)?;
    for file in &package.files {
        let destination = root.join(&file.path);
        if let Some(parent) = destination.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::write(&destination, &file.bytes)?;
    }
    crate::persistence::write_json_atomic(&root.join("manifest.json"), &package.manifest, false)?;
    std::fs::write(root.join("package.bin"), &package.bytes)?;
    Ok(package.report())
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
