//! Signed content archive contracts.

use keystone as k;
use k::content_archive::ContentArchive;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const SIGNING_KEY: &[u8] = b"archive-key-v1";

fn empty_root() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("keystone-archive-sign-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn source_root() -> PathBuf {
    let path = empty_root();
    fs::write(path.join("asset.txt"), b"signed asset content").unwrap();
    path
}

#[test]
fn signed_archive_is_byte_stable_and_tagged() {
    let root = source_root();
    let first = ContentArchive::export_signed(&root, &["asset.txt"], SIGNING_KEY).unwrap();
    let second = ContentArchive::export_signed(&root, &["asset.txt"], SIGNING_KEY).unwrap();
    assert_eq!(first, second);
    assert!(first.starts_with(b"KSAR3"));
    let unsigned = ContentArchive::export_compressed(&root, &["asset.txt"]).unwrap();
    assert_eq!(first.len(), unsigned.len() + 32);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn correct_key_verifies_and_extracts() {
    let root = source_root();
    let destination = empty_root();
    let archive = ContentArchive::export_signed(&root, &["asset.txt"], SIGNING_KEY).unwrap();
    let manifest = ContentArchive::verify_with_key(&archive, SIGNING_KEY).unwrap();
    assert_eq!(manifest.entries.len(), 1);
    assert!(ContentArchive::verify(&archive).is_err(), "key-less APIs must reject signed archives");
    let decoded = ContentArchive::extract_with_key(&archive, SIGNING_KEY, &destination).unwrap();
    assert!(decoded.verify(&destination).unwrap());
    assert_eq!(fs::read(destination.join("asset.txt")).unwrap(), b"signed asset content");
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&destination);
}

#[test]
fn wrong_key_and_tampered_payload_are_rejected_before_writing() {
    let root = source_root();
    let destination = empty_root();
    let archive = ContentArchive::export_signed(&root, &["asset.txt"], SIGNING_KEY).unwrap();
    assert!(ContentArchive::verify_with_key(&archive, b"different-key").is_err());
    let mut tampered = archive.clone();
    let index = tampered.windows(b"signed asset content".len())
        .position(|window| window == b"signed asset content").unwrap();
    tampered[index] ^= 0x01;
    assert!(ContentArchive::extract_with_key(&tampered, SIGNING_KEY, &destination).is_err());
    assert!(!destination.join("asset.txt").exists());
    let mut bad_tag = archive;
    let last = bad_tag.len() - 1;
    bad_tag[last] ^= 0x01;
    assert!(ContentArchive::verify_with_key(&bad_tag, SIGNING_KEY).is_err());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&destination);
}

#[test]
fn truncated_signed_archives_are_rejected() {
    let root = source_root();
    let archive = ContentArchive::export_signed(&root, &["asset.txt"], SIGNING_KEY).unwrap();
    assert!(ContentArchive::verify_with_key(&archive[..archive.len() - 1], SIGNING_KEY).is_err());
    assert!(ContentArchive::verify_with_key(b"KSAR3", SIGNING_KEY).is_err());
    let _ = fs::remove_dir_all(&root);
}
