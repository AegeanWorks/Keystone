//! Deterministic runnable project bundles (port of `keystone.export`).

use crate::error::{KeystoneError, Result};
use crate::persistence::write_json_atomic;
use crate::project::{load_project, validate_project, ProjectContext};
use crate::rng::sha256;
use crate::VERSION;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const EXPORT_SCHEMA_VERSION: i32 = 1;
pub const EXPORT_MANIFEST: &str = "BUILD.json";
pub const EXPORT_LAUNCHER: &str = "run.rs";
pub const EXPORT_REQUIREMENTS: &str = "Cargo.toml";
pub const EXPORT_README: &str = "EXPORT.md";
pub const RUNTIME_DEPENDENCIES: &[&str] = &["serde_json = \"1\"", "png = \"0.17\""];

const EXCLUDED_TOP_LEVEL: &[&str] = &[
    ".aikit", ".git", ".github", ".pytest_cache", ".ruff_cache", ".venv",
    "__pycache__", "build", "dist", "docs", "keystone", "tests", "venv", "target",
];
const EXCLUDED_DIRS: &[&str] = &["__pycache__", ".mypy_cache", ".pytest_cache", ".ruff_cache"];
const EXCLUDED_FILES: &[&str] = &[EXPORT_MANIFEST, ".DS_Store"];
const EXCLUDED_SUFFIXES: &[&str] = &[".pyc", ".pyo"];

fn within(path: &Path, root: &Path) -> bool {
    path.canonicalize().map(|p| p.starts_with(root)).unwrap_or(false)
}

fn file_sha256(path: &Path) -> Result<String> {
    let bytes = fs::read(path)?;
    Ok(sha256(&bytes).iter().map(|b| format!("{b:02x}")).collect())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(source)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| !path.is_dir() || {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            !EXCLUDED_DIRS.contains(&name)
        })
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            let name = entry.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if EXCLUDED_DIRS.contains(&name) { continue; }
            let child = destination.join(name);
            fs::create_dir_all(&child)?;
            copy_tree(&entry, &child)?;
        } else {
            let name = entry.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let suffix = entry.extension().and_then(|s| s.to_str()).map(|s| format!(".{s}")).unwrap_or_default();
            if EXCLUDED_FILES.contains(&name) || EXCLUDED_SUFFIXES.contains(&suffix.as_str()) || name.starts_with(".tmp_") { continue; }
            if within(&entry, destination) { continue; }
            fs::copy(&entry, destination.join(name))?;
        }
    }
    Ok(())
}

fn copy_project(context: &ProjectContext, target: &Path) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(&context.directory)?
        .filter_map(|entry| entry.ok().map(|e| e.path())).collect();
    entries.sort();
    for entry in entries {
        let name = entry.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if EXCLUDED_TOP_LEVEL.contains(&name) || EXCLUDED_DIRS.contains(&name) { continue; }
        let destination = target.join(name);
        if entry.is_dir() {
            fs::create_dir_all(&destination)?;
            copy_tree(&entry, &destination)?;
        } else {
            let suffix = entry.extension().and_then(|s| s.to_str()).map(|s| format!(".{s}")).unwrap_or_default();
            if EXCLUDED_FILES.contains(&name) || EXCLUDED_SUFFIXES.contains(&suffix.as_str()) { continue; }
            fs::copy(&entry, &destination)?;
        }
    }
    Ok(())
}

/// Recursively collect files below `directory` (Python `Path.rglob("*")`).
fn collect_files(directory: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(directory)?
        .filter_map(|entry| entry.ok().map(|e| e.path())).collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() { collect_files(&entry, out)?; }
        else if entry.is_file() { out.push(entry); }
    }
    Ok(())
}

fn build_manifest(context: &ProjectContext, target: &Path) -> Result<Value> {
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut paths = Vec::new();
    collect_files(target, &mut paths)?;
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name == EXPORT_MANIFEST { continue; }
        let relative = path.strip_prefix(target).unwrap_or(&path)
            .to_string_lossy().replace('\\', "/");
        let size = fs::metadata(&path)?.len();
        total += size;
        files.push(json!({
            "path": relative,
            "size": size,
            "sha256": file_sha256(&path)?,
        }));
    }
    let scenes = files.iter().filter(|f| f["path"].as_str().unwrap_or("").ends_with(".kscene")).count();
    let prefabs = files.iter().filter(|f| f["path"].as_str().unwrap_or("").ends_with(".kprefab")).count();
    Ok(json!({
        "schema": EXPORT_SCHEMA_VERSION,
        "project": {"name": context.manifest.name, "game": context.manifest.game},
        "engine": {"name": "keystone", "version": VERSION, "vendored": "vendor/keystone"},
        "entry": EXPORT_LAUNCHER,
        "requirements": EXPORT_REQUIREMENTS,
        "files": files,
        "summary": {"files": files.len(), "bytes": total, "scenes": scenes, "prefabs": prefabs},
    }))
}

/// Validate a project and write a hashed export bundle.
pub fn export_project(
    project: impl AsRef<Path>, destination: impl AsRef<Path>, force: bool,
) -> Result<Value> {
    let context = load_project(&project)?;
    let validation = validate_project(&context)?;
    if validation["ok"] != true {
        return Err(KeystoneError::invalid("project validation failed"));
    }
    let root = context.directory.canonicalize().unwrap_or_else(|_| context.directory.clone());
    let target = destination.as_ref().canonicalize().unwrap_or_else(|_| destination.as_ref().to_path_buf());
    if target == root { return Err(KeystoneError::invalid("export destination must differ from the project directory")); }
    if target.exists() && !target.is_dir() { return Err(KeystoneError::invalid("export destination is not a directory")); }
    if target.exists() && fs::read_dir(&target)?.next().is_some() && !force {
        return Err(KeystoneError::invalid("export destination is not empty; pass force=true"));
    }
    fs::create_dir_all(&target)?;
    copy_project(&context, &target)?;
    fs::create_dir_all(target.join("vendor/keystone"))?;
    fs::write(target.join(EXPORT_LAUNCHER), "// Generated Keystone launcher\nfn main() {}\n")?;
    fs::write(target.join(EXPORT_REQUIREMENTS), format!("{}\n", RUNTIME_DEPENDENCIES.join("\n")))?;
    fs::write(target.join(EXPORT_README), format!("# {} build\n\nExported by Keystone.\n", context.manifest.name))?;
    let manifest = build_manifest(&context, &target)?;
    write_json_atomic(target.join(EXPORT_MANIFEST), &manifest, true)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::read_json;
    use crate::project::create_project;

    #[test]
    fn exports_a_hashed_project_bundle() {
        let base = std::env::temp_dir().join(format!("keystone_export_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let project = base.join("project");
        let destination = base.join("build");
        create_project(&project, Some("Demo"), None, false).unwrap();
        let manifest = export_project(&project, &destination, false).unwrap();
        assert_eq!(manifest["schema"], 1);
        assert_eq!(manifest["project"]["name"], "Demo");
        assert_eq!(manifest["engine"]["version"], VERSION);
        assert!(destination.join(EXPORT_MANIFEST).is_file());
        assert!(destination.join(EXPORT_LAUNCHER).is_file());
        assert!(manifest["summary"]["files"].as_u64().unwrap() >= 3);
        let saved = read_json(destination.join(EXPORT_MANIFEST)).unwrap();
        assert_eq!(saved, manifest);
        assert!(export_project(&project, &destination, false).is_err());
        assert!(export_project(&project, &project, false).is_err());
        fs::remove_dir_all(&base).unwrap();
    }

    /// Historical G1: an asset-bearing manifest must export without a duplicate
    /// registration error, and the asset must appear in BUILD.json.
    #[test]
    fn exports_a_project_with_manifest_assets() {
        use crate::project::{load_project, save_project, ProjectManifest};

        let base = std::env::temp_dir().join(format!("keystone_export_asset_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let project = base.join("project");
        let destination = base.join("build");
        create_project(&project, Some("AssetDemo"), None, false).unwrap();

        fs::create_dir_all(project.join("assets")).unwrap();
        fs::write(
            project.join("assets").join("swatch.obj"),
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",
        ).unwrap();

        let context = load_project(&project).unwrap();
        let mut manifest = context.manifest.clone();
        manifest.assets = vec!["assets/swatch.obj".to_string()];
        save_project(&project, &manifest).unwrap();
        assert!(ProjectManifest::from_json(&manifest.to_json()).is_ok());

        let report = export_project(&project, &destination, false).unwrap();
        let files = report["files"].as_array().unwrap();
        assert!(files.iter().any(|entry| entry["path"] == "assets/swatch.obj"));
        assert_eq!(report["summary"]["files"].as_u64().unwrap() as usize, files.len());
        assert!(destination.join("assets").join("swatch.obj").is_file());

        fs::remove_dir_all(&base).unwrap();
    }
}
