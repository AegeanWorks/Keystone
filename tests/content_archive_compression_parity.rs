//! Deterministic compressed content archive contracts.

use keystone as k;
use k::content_archive::ContentArchive;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_root() -> PathBuf {
    let path = empty_root();
    fs::write(path.join("repeat.bin"), vec![b'a'; 4096]).unwrap();
    fs::write(path.join("mixed.bin"), (0..512).map(|index| (index % 251) as u8).collect::<Vec<_>>()).unwrap();
    path
}

fn empty_root() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("keystone-archive-rle-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn compressed_archive_is_byte_stable_and_smaller() {
    let root = temp_root();
    let paths = ["repeat.bin", "mixed.bin"];
    let first = ContentArchive::export_compressed(&root, &paths).unwrap();
    let second = ContentArchive::export_compressed(&root, &paths).unwrap();
    assert_eq!(first, second);
    assert!(first.starts_with(b"KSAR2"));
    let raw = ContentArchive::export(&root, &paths).unwrap();
    assert!(first.len() < raw.len(), "repetitive assets should compress");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn compressed_archive_extracts_and_verifies() {
    let root = temp_root();
    let destination = empty_root();
    let archive = ContentArchive::export_compressed(&root, &["repeat.bin", "mixed.bin"]).unwrap();
    let manifest = ContentArchive::verify(&archive).unwrap();
    assert_eq!(manifest.entries.len(), 2);
    assert!(manifest.verify(&destination).is_err());
    let decoded = ContentArchive::extract(&archive, &destination).unwrap();
    assert!(decoded.verify(&destination).unwrap());
    assert_eq!(fs::read(destination.join("repeat.bin")).unwrap(), vec![b'a'; 4096]);
    assert_eq!(fs::read(destination.join("mixed.bin")).unwrap(), fs::read(root.join("mixed.bin")).unwrap());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&destination);
}

#[test]
fn compressed_payload_tampering_is_rejected() {
    let root = temp_root();
    let mut archive = ContentArchive::export_compressed(&root, &["repeat.bin"]).unwrap();
    let index = archive.windows(2).position(|window| window == [255, b'a']).unwrap();
    archive[index + 2] ^= 0x01;
    assert!(ContentArchive::verify(&archive).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn legacy_archives_still_decode_and_malformed_flags_fail() {
    let root = temp_root();
    let legacy = ContentArchive::export(&root, &["repeat.bin"]).unwrap();
    assert!(legacy.starts_with(b"KSAR1"));
    assert!(ContentArchive::verify(&legacy).is_ok());
    let mut compressed = ContentArchive::export_compressed(&root, &["repeat.bin"]).unwrap();
    let path = b"repeat.bin";
    let path_index = compressed.windows(path.len()).position(|window| window == path).unwrap();
    let flag_index = path_index + path.len();
    compressed[flag_index] = 9;
    assert!(ContentArchive::verify(&compressed).is_err());
    let _ = fs::remove_dir_all(&root);
}
