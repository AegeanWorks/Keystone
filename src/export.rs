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

/// Imperative shell for the export lifecycle. Every I/O step (load, validate,
/// target check, copy, hash, write) is performed only when the pure core asks
/// for it via `next_action`. `trace` records every intermediate state so tests
/// can prove the shell followed the state machine; pass an empty vec otherwise.
pub fn export_project_traced(
    project: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    force: bool,
    trace: &mut Vec<crate::project_lifecycle::LifecycleState>,
) -> Result<Value> {
    use crate::project_lifecycle::{
        next_action, transition, LifecycleAction, LifecycleEvent, LifecycleState,
    };

    let mut state = LifecycleState::Idle;
    trace.push(state.clone());
    let mut context: Option<ProjectContext> = None;
    let mut target: Option<PathBuf> = None;
    let mut manifest: Option<Value> = None;

    loop {
        match next_action(&state) {
            LifecycleAction::Load => {
                state = match load_project(&project) {
                    Ok(loaded) => {
                        context = Some(loaded);
                        transition(state, LifecycleEvent::Loaded)
                    }
                    Err(error) => transition(state, LifecycleEvent::Fail(error.to_string())),
                };
            }
            LifecycleAction::Validate => {
                let loaded = context.as_ref().expect("load precedes validation");
                state = match validate_project(loaded) {
                    Ok(value) => transition(state, LifecycleEvent::Validated {
                        ok: value["ok"] == true,
                    }),
                    Err(error) => transition(state, LifecycleEvent::Fail(error.to_string())),
                };
            }
            LifecycleAction::CheckTarget => {
                let loaded = context.as_ref().expect("load precedes target check");
                let root = loaded.directory.canonicalize()
                    .unwrap_or_else(|_| loaded.directory.clone());
                let resolved = destination.as_ref().canonicalize()
                    .unwrap_or_else(|_| destination.as_ref().to_path_buf());
                if resolved.exists() && !resolved.is_dir() {
                    state = transition(state, LifecycleEvent::Fail(
                        "export destination is not a directory".to_string(),
                    ));
                } else {
                    let empty_or_forced = if resolved.exists() {
                        force || fs::read_dir(&resolved)
                            .map(|mut entries| entries.next().is_none())
                            .unwrap_or(false)
                    } else {
                        true
                    };
                    state = transition(state, LifecycleEvent::TargetChecked {
                        differs: resolved != root,
                        empty_or_forced,
                    });
                    if state == LifecycleState::TargetReady {
                        target = Some(resolved);
                    }
                }
            }
            LifecycleAction::Copy => {
                let loaded = context.as_ref().expect("load precedes copy");
                let destination_path = target.as_ref().expect("target checked before copy");
                let outcome = (|| -> Result<()> {
                    fs::create_dir_all(destination_path)?;
                    copy_project(loaded, destination_path)?;
                    fs::create_dir_all(destination_path.join("vendor/keystone"))?;
                    fs::write(destination_path.join(EXPORT_LAUNCHER),
                        "// Generated Keystone launcher\nfn main() {}\n")?;
                    fs::write(destination_path.join(EXPORT_REQUIREMENTS),
                        format!("{}\n", RUNTIME_DEPENDENCIES.join("\n")))?;
                    fs::write(destination_path.join(EXPORT_README),
                        format!("# {} build\n\nExported by Keystone.\n", loaded.manifest.name))?;
                    Ok(())
                })();
                state = match outcome {
                    Ok(()) => transition(state, LifecycleEvent::Copied),
                    Err(error) => transition(state, LifecycleEvent::Fail(error.to_string())),
                };
            }
            LifecycleAction::Hash => {
                let loaded = context.as_ref().expect("load precedes hashing");
                let destination_path = target.as_ref().expect("target checked before hashing");
                state = match build_manifest(loaded, destination_path) {
                    Ok(value) => {
                        manifest = Some(value);
                        transition(state, LifecycleEvent::Hashed)
                    }
                    Err(error) => transition(state, LifecycleEvent::Fail(error.to_string())),
                };
            }
            LifecycleAction::WriteManifest => {
                let destination_path = target.as_ref().expect("target checked before writing");
                let value = manifest.as_ref().expect("hash precedes manifest write");
                state = match write_json_atomic(destination_path.join(EXPORT_MANIFEST), value, true) {
                    Ok(()) => transition(state, LifecycleEvent::Written),
                    Err(error) => transition(state, LifecycleEvent::Fail(error.to_string())),
                };
            }
            LifecycleAction::Done => return Ok(manifest.expect("manifest written")),
            LifecycleAction::Fail => {
                return Err(KeystoneError::invalid(
                    state.rejection().unwrap_or("export failed").to_string(),
                ));
            }
        }
        trace.push(state.clone());
    }
}

/// Validate a project and write a hashed export bundle.
pub fn export_project(
    project: impl AsRef<Path>, destination: impl AsRef<Path>, force: bool,
) -> Result<Value> {
    export_project_traced(project, destination, force, &mut Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::read_json;
    use crate::project::create_project;

    #[test]
    fn shell_follows_the_pure_lifecycle_trace() {
        use crate::project_lifecycle::LifecycleState;

        let base = std::env::temp_dir().join(format!("keystone_export_trace_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let project = base.join("project");
        let destination = base.join("build");
        create_project(&project, Some("Traced"), None, false).unwrap();

        let mut trace = Vec::new();
        let manifest = export_project_traced(&project, &destination, false, &mut trace).unwrap();
        assert_eq!(manifest["project"]["name"], "Traced");
        assert_eq!(trace, vec![
            LifecycleState::Idle,
            LifecycleState::Loaded,
            LifecycleState::Validated,
            LifecycleState::TargetReady,
            LifecycleState::Copied,
            LifecycleState::Hashed,
            LifecycleState::Exported,
        ], "the I/O shell must advance exactly through the pure states");

        // A rejected target ends in a typed Failed state, not a panic.
        let mut bad_trace = Vec::new();
        let error = export_project_traced(&project, &project, false, &mut bad_trace).unwrap_err();
        assert!(error.to_string().contains("differ"));
        assert!(matches!(bad_trace.last(), Some(LifecycleState::Failed(_))));

        fs::remove_dir_all(&base).unwrap();
    }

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
