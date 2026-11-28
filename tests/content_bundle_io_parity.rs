//! Atomic content bundle manifest I/O contracts.

use keystone::content_bundle::ContentBundle;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_root() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("keystone-bundle-io-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("a.txt"), b"alpha").unwrap();
    path
}

#[test]
fn manifest_write_read_round_trips_with_stable_bytes() {
    let root = temp_root();
    let manifest = ContentBundle::build(&root, &["a.txt"]).unwrap();
    let first = root.join("bundle.json");
    let second = root.join("bundle-2.json");
    manifest.write(&first).unwrap();
    manifest.write(&second).unwrap();
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
    assert_eq!(ContentBundle::read(&first).unwrap(), manifest);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn atomic_write_leaves_no_temporary_files() {
    let root = temp_root();
    let manifest = ContentBundle::build(&root, &["a.txt"]).unwrap();
    let path = root.join("manifest.json");
    manifest.write(&path).unwrap();
    let files = fs::read_dir(&root).unwrap().filter_map(Result::ok).count();
    assert_eq!(files, 2, "expected source file and final manifest only");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn malformed_and_missing_manifests_are_rejected() {
    let root = temp_root();
    let path = root.join("manifest.json");
    assert!(ContentBundle::read(&path).is_err());
    fs::write(&path, b"not json").unwrap();
    assert!(ContentBundle::read(&path).is_err());
    let _ = fs::remove_dir_all(&root);
}
