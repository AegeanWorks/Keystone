//! KSAR1 archive integrity contracts.

use keystone::content_archive::ContentArchive;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_root() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("keystone-archive-verify-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("a.txt"), b"alpha content").unwrap();
    path
}

#[test]
fn verify_accepts_a_fresh_archive() {
    let root = temp_root();
    let archive = ContentArchive::export(&root, &["a.txt"]).unwrap();
    let manifest = ContentArchive::verify(&archive).unwrap();
    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.entries[0].path, "a.txt");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn verify_rejects_a_tampered_payload() {
    let root = temp_root();
    let mut archive = ContentArchive::export(&root, &["a.txt"]).unwrap();
    let index = archive.windows(b"alpha content".len())
        .position(|window| window == b"alpha content").unwrap();
    archive[index] ^= 0x01;
    assert!(ContentArchive::verify(&archive).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn extraction_rejects_tampered_archive_before_writing_files() {
    let root = temp_root();
    let destination = std::env::temp_dir().join(format!(
        "keystone-archive-empty-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&destination);
    fs::create_dir_all(&destination).unwrap();
    let mut archive = ContentArchive::export(&root, &["a.txt"]).unwrap();
    let index = archive.windows(b"alpha content".len())
        .position(|window| window == b"alpha content").unwrap();
    archive[index] ^= 0x01;
    assert!(ContentArchive::extract(&archive, &destination).is_err());
    assert!(!destination.join("a.txt").exists());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&destination);
}

#[test]
fn verify_rejects_truncated_archives() {
    let root = temp_root();
    let archive = ContentArchive::export(&root, &["a.txt"]).unwrap();
    assert!(ContentArchive::verify(&archive[..archive.len() - 1]).is_err());
    let _ = fs::remove_dir_all(&root);
}
