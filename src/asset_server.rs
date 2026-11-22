//! Handle-based asset loading with deterministic, frame-boundary completion.
//!
//! A load is queued immediately and resolved only when `update` is pumped, so
//! replay hashes never depend on I/O timing. Unlike the synchronous
//! `AssetRegistry::refresh`, callers hold typed handles that stay valid across
//! frames and can be released explicitly.

use crate::error::Result;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

/// A typed, copyable reference to a queued asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetHandle<T> {
    id: u64,
    _marker: PhantomData<fn() -> T>,
}

/// Lifecycle state of a queued asset.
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

struct Entry<T> {
    path: PathBuf,
    state: LoadState,
    asset: Option<T>,
    error: Option<String>,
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
            state: LoadState::Queued,
            asset: None,
            error: None,
        });
        AssetHandle { id: self.next, _marker: PhantomData }
    }

    /// Resolve every queued load using `loader`, in ascending handle order.
    /// Returns the number of entries that transitioned out of `Queued`.
    pub fn update<F>(&mut self, loader: F) -> usize
    where F: Fn(&Path) -> Result<T> {
        let mut ids: Vec<u64> = self.entries.iter()
            .filter(|(_, entry)| entry.state == LoadState::Queued)
            .map(|(id, _)| *id).collect();
        ids.sort_unstable();
        for id in ids {
            let path = self.entries[&id].path.clone();
            match loader(&path) {
                Ok(asset) => {
                    let entry = self.entries.get_mut(&id).expect("queued entry");
                    entry.asset = Some(asset);
                    entry.state = LoadState::Ready;
                }
                Err(error) => {
                    let entry = self.entries.get_mut(&id).expect("queued entry");
                    entry.error = Some(error.to_string());
                    entry.state = LoadState::Failed;
                }
            }
        }
        self.entries.values()
            .filter(|entry| entry.state != LoadState::Queued).count()
    }

    pub fn get(&self, handle: AssetHandle<T>) -> Option<&T> {
        self.entries.get(&handle.id)?.asset.as_ref()
    }

    pub fn state(&self, handle: AssetHandle<T>) -> Option<LoadState> {
        self.entries.get(&handle.id).map(|entry| entry.state)
    }

    pub fn path(&self, handle: AssetHandle<T>) -> Option<&Path> {
        self.entries.get(&handle.id).map(|entry| entry.path.as_path())
    }

    pub fn error(&self, handle: AssetHandle<T>) -> Option<&str> {
        self.entries.get(&handle.id).and_then(|entry| entry.error.as_deref())
    }

    /// Release an asset. Returns false for unknown handles or double-unload.
    pub fn unload(&mut self, handle: AssetHandle<T>) -> bool {
        self.entries.remove(&handle.id).is_some()
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    pub fn report(&self) -> Value {
        let mut queued = 0usize;
        let mut ready = 0usize;
        let mut failed = 0usize;
        for entry in self.entries.values() {
            match entry.state {
                LoadState::Queued => queued += 1,
                LoadState::Ready => ready += 1,
                LoadState::Failed => failed += 1,
            }
        }
        json!({"total": self.entries.len(), "queued": queued, "ready": ready, "failed": failed})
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
    fn unload_releases_and_handles_are_stable() {
        let mut server: AssetServer<u32> = AssetServer::new();
        let first = server.load("a");
        let second = server.load("b");
        assert_ne!(first, second);
        server.update(|_| Ok(1));
        assert!(server.unload(first));
        assert!(!server.unload(first));
        assert_eq!(server.get(second), Some(&1));
        assert_eq!(server.len(), 1);
        assert_eq!(server.path(second), Some(Path::new("b")));
    }

    #[test]
    fn mesh_server_loads_a_real_obj() {
        let base = std::env::temp_dir().join(format!("keystone_asset_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("triangle.obj");
        std::fs::write(&path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();

        let mut server = MeshServer::load_obj_server();
        let handle = server.load(&path);
        assert_eq!(server.update_obj(), 1);
        assert_eq!(server.get(handle).unwrap().triangle_count(), 1);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
