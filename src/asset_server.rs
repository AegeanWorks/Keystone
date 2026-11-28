//! Handle-based asset loading with deterministic, frame-boundary completion.
//!
//! A load is queued immediately and resolved only when `update` is pumped, so
//! replay hashes never depend on I/O timing. All lifecycle decisions live in
//! the pure `asset_lifecycle` core; this module is the imperative shell that
//! owns the handles, the `HashMap` and the caller-supplied loader closure.

use crate::asset_lifecycle::{next_action, summarize, transition, LifecycleAction, LoadEvent, LoadPhase};
use crate::error::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

/// A typed, copyable reference to a queued asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetHandle<T> {
    id: u64,
    _marker: PhantomData<fn() -> T>,
}

/// Public lifecycle projection of a queued asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadState {
    Queued,
    Ready,
    Failed,
}

impl LoadState {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Queued => "queued", Self::Ready => "ready", Self::Failed => "failed" }
    }
}

impl From<&LoadPhase> for LoadState {
    fn from(phase: &LoadPhase) -> Self {
        match phase {
            LoadPhase::Queued => Self::Queued,
            LoadPhase::Ready => Self::Ready,
            LoadPhase::Failed(_) => Self::Failed,
            LoadPhase::Untracked => Self::Queued,
        }
    }
}

struct Entry<T> {
    path: PathBuf,
    phase: LoadPhase,
    asset: Option<T>,
}

/// A deterministic loader for one asset type, pumped once per frame.
pub struct AssetServer<T> {
    next: u64,
    entries: HashMap<u64, Entry<T>>,
}

impl<T> Default for AssetServer<T> {
    fn default() -> Self { Self { next: 0, entries: HashMap::new() } }
}

impl<T> AssetServer<T> {
    pub fn new() -> Self { Self::default() }

    /// Queue a load. The returned handle resolves on the next `update`.
    pub fn load(&mut self, path: impl AsRef<Path>) -> AssetHandle<T> {
        self.next += 1;
        self.entries.insert(self.next, Entry {
            path: path.as_ref().to_path_buf(),
            phase: transition(LoadPhase::Untracked, LoadEvent::Queued),
            asset: None,
        });
        AssetHandle { id: self.next, _marker: PhantomData }
    }

    /// Resolve every queued load using `loader`, in ascending handle order.
    /// The only I/O is the caller-supplied closure; the core decides which
    /// entries are pending and what their next phase is.
    pub fn update<F>(&mut self, loader: F) -> usize
    where F: Fn(&Path) -> Result<T> {
        let mut ids: Vec<u64> = self.entries.iter()
            .filter(|(_, entry)| next_action(&entry.phase) == LifecycleAction::Load)
            .map(|(id, _)| *id).collect();
        ids.sort_unstable();
        for id in ids {
            let path = self.entries[&id].path.clone();
            let event = match loader(&path) {
                Ok(asset) => {
                    let entry = self.entries.get_mut(&id).expect("queued entry");
                    entry.asset = Some(asset);
                    LoadEvent::Resolved
                }
                Err(error) => LoadEvent::Failed(error.to_string()),
            };
            let entry = self.entries.get_mut(&id).expect("queued entry");
            entry.phase = transition(entry.phase.clone(), event);
        }
        self.entries.values()
            .filter(|entry| entry.phase != LoadPhase::Queued).count()
    }

    pub fn get(&self, handle: AssetHandle<T>) -> Option<&T> {
        let entry = self.entries.get(&handle.id)?;
        entry.phase.is_ready().then_some(entry.asset.as_ref()).flatten()
    }

    pub fn state(&self, handle: AssetHandle<T>) -> Option<LoadState> {
        self.entries.get(&handle.id).map(|entry| LoadState::from(&entry.phase))
    }

    pub fn path(&self, handle: AssetHandle<T>) -> Option<&Path> {
        self.entries.get(&handle.id).map(|entry| entry.path.as_path())
    }

    pub fn error(&self, handle: AssetHandle<T>) -> Option<&str> {
        self.entries.get(&handle.id).and_then(|entry| entry.phase.rejection())
    }

    /// Release an asset. Returns false for unknown handles or double-unload.
    pub fn unload(&mut self, handle: AssetHandle<T>) -> bool {
        self.entries.remove(&handle.id).is_some()
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    /// Pure projection through the core's `summarize` function.
    pub fn report(&self) -> Value {
        let phases: Vec<LoadPhase> = self.entries.values()
            .map(|entry| entry.phase.clone()).collect();
        summarize(&phases)
    }
}

/// Convenience server for mesh assets loaded from `.obj` files.
pub type MeshServer = AssetServer<crate::geometry::MeshData>;

impl MeshServer {
    pub fn load_obj_server() -> Self {
        Self::new()
    }

    pub fn update_obj(&mut self) -> usize {
        self.update(|path| crate::obj_loader::load_obj(path))
    }
}

/// Convenience server for normalised imported scenes.
pub type ImportedServer = AssetServer<crate::production_assets::ImportedScene>;

impl ImportedServer {
    pub fn load_imported_server() -> Self { Self::new() }

    pub fn update_imported(&mut self, scene: crate::production_assets::ImportedScene) -> usize {
        self.update(|_path| Ok(scene.clone()))
    }
}

/// Convenience server for cooked assets loaded as raw bytes with digests.
pub type CookedServer = AssetServer<crate::content_build::CookedAsset>;

impl CookedServer {
    pub fn load_cooked_server() -> Self { Self::new() }

    pub fn update_cooked(&mut self) -> usize {
        self.update(|path| crate::content_build::CookedAsset::from_path(path))
    }
}

/// Convenience server for authored RGBA textures loaded from PNG files.
pub type TextureServer = AssetServer<crate::texture::TextureData>;

impl TextureServer {
    pub fn load_png_server() -> Self {
        Self::new()
    }

    pub fn update_png(&mut self) -> usize {
        self.update(|path| crate::texture::TextureData::from_png(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_resolve_only_when_pumped() {
        let mut server: AssetServer<u32> = AssetServer::new();
        let handle = server.load("a.bin");
        assert_eq!(server.state(handle), Some(LoadState::Queued));
        assert!(server.get(handle).is_none());
        let resolved = server.update(|path| {
            if path.ends_with("a.bin") { Ok(42) } else { Err(crate::error::KeystoneError::invalid("missing")) }
        });
        assert_eq!(resolved, 1);
        assert_eq!(server.state(handle), Some(LoadState::Ready));
        assert_eq!(server.get(handle), Some(&42));
        assert_eq!(server.report()["ready"], 1);
    }

    #[test]
    fn failures_are_recorded_not_panics() {
        let mut server: AssetServer<u32> = AssetServer::new();
        let handle = server.load("bad.bin");
        server.update(|_| Err(crate::error::KeystoneError::invalid("corrupt")));
        assert_eq!(server.state(handle), Some(LoadState::Failed));
        assert!(server.get(handle).is_none());
        assert!(server.error(handle).unwrap().contains("corrupt"));
        assert_eq!(server.report()["failed"], 1);
    }

    #[test]
    fn core_drives_the_shell_in_ascending_handle_order() {
        let mut server: AssetServer<u32> = AssetServer::new();
        let first = server.load("first.bin");
        let second = server.load("second.bin");
        let seen = std::cell::RefCell::new(Vec::new());
        let count = server.update(|path| {
            seen.borrow_mut().push(path.to_string_lossy().to_string());
            Ok(1)
        });
        assert_eq!(count, 2);
        assert_eq!(seen.into_inner(), vec!["first.bin".to_string(), "second.bin".to_string()]);
        assert!(server.get(first).is_some());
        assert!(server.get(second).is_some());
        assert!(server.unload(first));
        assert!(!server.unload(first));
        assert_eq!(server.len(), 1);
    }
}
