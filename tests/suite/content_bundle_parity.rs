//! Deterministic production content bundle contracts.

use keystone::content_bundle::{ContentBundle, BUNDLE_VERSION, MAX_BUNDLE_FILE_BYTES};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_root() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("keystone-bundle-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn manifests_are_sorted_and_deterministic() {
    let root = temp_root();
    fs::write(root.join("b.txt"), b"second").unwrap();
    fs::write(root.join("a.txt"), b"first").unwrap();
    let first = ContentBundle::build(&root, &["b.txt", "a.txt"]).unwrap();
    let second = ContentBundle::build(&root, &["a.txt", "b.txt"]).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.version, BUNDLE_VERSION);
    assert_eq!(first.entries[0].path, "a.txt");
    assert_eq!(first.entries[1].path, "b.txt");
    assert_eq!(first.digest("a.txt"), second.digest("a.txt"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn verify_detects_changed_asset_content() {
    let root = temp_root();
    fs::write(root.join("asset.bin"), b"original").unwrap();
    let manifest = ContentBundle::build(&root, &["asset.bin"]).unwrap();
    assert!(manifest.verify(&root).unwrap());
    fs::write(root.join("asset.bin"), b"tampered").unwrap();
    assert!(!manifest.verify(&root).unwrap());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn manifest_rejects_traversal_absolute_paths_and_missing_files() {
    let root = temp_root();
    fs::write(root.join("ok.txt"), b"ok").unwrap();
    assert!(ContentBundle::build(&root, &["../secret.txt"]).is_err());
    assert!(ContentBundle::build(&root, &[root.join("ok.txt").to_str().unwrap()]).is_err());
    assert!(ContentBundle::build(&root, &["missing.txt"]).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn oversized_files_are_rejected() {
    let root = temp_root();
    fs::write(root.join("large.bin"), vec![0u8; MAX_BUNDLE_FILE_BYTES + 1]).unwrap();
    assert!(ContentBundle::build(&root, &["large.bin"]).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn json_round_trips_and_rejects_unknown_versions() {
    let root = temp_root();
    fs::write(root.join("a.txt"), b"data").unwrap();
    let manifest = ContentBundle::build(&root, &["a.txt"]).unwrap();
    let value = manifest.to_json();
    assert_eq!(ContentBundle::from_json(&value).unwrap(), manifest);
    let mut bad = value;
    bad["version"] = json!(BUNDLE_VERSION + 1);
    assert!(ContentBundle::from_json(&bad).is_err());
    let _ = fs::remove_dir_all(&root);
}
