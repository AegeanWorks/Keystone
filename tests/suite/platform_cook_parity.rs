//! Deterministic platform cook target and packaged export contracts.

use keystone as k;
use k::content_build::{package_for_platform, Platform, PlatformTarget, write_package};
use k::content_pipeline::cook_platform_bundle;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn sources() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("assets/mesh.bin".to_string(), b"mesh".to_vec()),
        ("assets/tex.bin".to_string(), b"texture".to_vec()),
    ])
}

fn target(platform: Platform) -> PlatformTarget {
    PlatformTarget::new(
        "demo", platform,
        vec!["assets/mesh.bin".to_string(), "assets/tex.bin".to_string()],
    ).unwrap()
}

#[test]
fn platform_names_are_validated() {
    for (text, platform) in [
        ("windows", Platform::Windows), ("linux", Platform::Linux), ("web", Platform::Web),
    ] {
        assert_eq!(Platform::from_str(text).unwrap(), platform);
        assert_eq!(platform.as_str(), text);
    }
    assert!(Platform::from_str("console").is_err());
    assert!(PlatformTarget::new("", Platform::Web, vec![]).is_err());
    assert!(PlatformTarget::new("demo", Platform::Web, vec![]).is_err());
}

#[test]
fn packages_are_byte_deterministic_and_platform_specific() {
    let sources = sources();
    let web = package_for_platform(&target(Platform::Web), &sources, "v1").unwrap();
    assert_eq!(web, package_for_platform(&target(Platform::Web), &sources, "v1").unwrap());
    assert_eq!(web.report()["platform"], "web");
    assert_ne!(web.bytes, package_for_platform(&target(Platform::Windows), &sources, "v1").unwrap().bytes);
    assert_ne!(web.bytes, package_for_platform(&target(Platform::Linux), &sources, "v1").unwrap().bytes);
    assert!(web.bytes.starts_with(b"KSPKG1\n"));
}

#[test]
fn platform_metadata_and_launchers_differ() {
    let sources = sources();
    let windows = package_for_platform(&target(Platform::Windows), &sources, "v1").unwrap();
    let linux = package_for_platform(&target(Platform::Linux), &sources, "v1").unwrap();
    let web = package_for_platform(&target(Platform::Web), &sources, "v1").unwrap();
    assert_eq!(windows.report()["launcher"], "run.exe");
    assert_eq!(linux.report()["launcher"], "./run");
    assert_eq!(web.report()["launcher"], "index.html");
    assert!(windows.files[0].path.contains('\\'));
    assert!(linux.files[0].path.contains('/'));
    assert!(web.files.iter().any(|file| file.path == "index.html"));
    assert_eq!(windows.files[0].digest.len(), 64);
}

#[test]
fn package_requires_all_target_files() {
    let mut partial = sources();
    partial.remove("assets/tex.bin");
    assert!(package_for_platform(&target(Platform::Linux), &partial, "v1").is_err());
}

#[test]
fn pipeline_writes_packaged_output() {
    let dir = PathBuf::from(std::env::temp_dir()).join(format!("keystone_platform_{}", std::process::id()));
    let package = cook_platform_bundle(
        &target(Platform::Web), &sources(), "v1", &dir).unwrap();
    assert!(dir.join("manifest.json").exists());
    assert!(dir.join("package.bin").exists());
    assert_eq!(std::fs::read(dir.join("package.bin")).unwrap(), package.bytes);
    assert!(dir.join("assets").join("mesh.bin").exists());
    assert_eq!(write_package(&package, &dir).unwrap()["platform"], "web");
    let _ = std::fs::remove_dir_all(dir);
}
