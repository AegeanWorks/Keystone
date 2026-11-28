//! Deterministic content archive export and extraction contracts.

use keystone::content_archive::ContentArchive;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_root() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("keystone-archive-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("b.txt"), b"beta").unwrap();
    fs::write(path.join("a.txt"), b"alpha").unwrap();
    path
}

#[test]
fn export_bytes_are_deterministic() {
    let root = temp_root();
    let first = ContentArchive::export(&root, &["b.txt", "a.txt"]).unwrap();
    let second = ContentArchive::export(&root, &["a.txt", "b.txt"]).unwrap();
    assert_eq!(first, second);
    assert!(first.starts_with(b"KSAR1"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn extraction_restores_manifest_and_asset_bytes() {
    let root = temp_root();
    let archive = ContentArchive::export(&root, &["a.txt", "b.txt"]).unwrap();
    let destination = temp_root();
    let manifest = ContentArchive::extract(&archive, &destination).unwrap();
    assert!(manifest.verify(&destination).unwrap());
    assert_eq!(fs::read(destination.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(fs::read(destination.join("b.txt")).unwrap(), b"beta");
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&destination);
}

#[test]
fn atomic_write_leaves_one_archive_file() {
    let root = temp_root();
    let path = root.join("bundle.ksar");
    ContentArchive::write(&root, &["a.txt"], &path).unwrap();
    let files = fs::read_dir(&root).unwrap().filter_map(Result::ok).count();
    assert_eq!(files, 3, "two inputs plus the final archive");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn malformed_and_traversal_archives_are_rejected() {
    let root = temp_root();
    let destination = temp_root();
    assert!(ContentArchive::extract(b"K", &destination).is_err());
    let manifest = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "entries": [{"path": "../evil", "len": 1, "digest": 0}],
    })).unwrap();
    let mut archive = Vec::new();
    archive.extend_from_slice(b"KSAR1");
    archive.extend_from_slice(&1u32.to_le_bytes());
    archive.extend_from_slice(&1u32.to_le_bytes());
    archive.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    archive.extend_from_slice(&manifest);
    archive.extend_from_slice(&7u16.to_le_bytes());
    archive.extend_from_slice(b"../evil");
    archive.extend_from_slice(&1u64.to_le_bytes());
    archive.push(b'x');
    assert!(ContentArchive::extract(&archive, &destination).is_err());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&destination);
}
