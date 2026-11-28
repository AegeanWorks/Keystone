//! Real platform launcher payloads and launch verification contracts.

use keystone as k;
use k::content_build::{package_for_platform, Platform, PlatformTarget};
use k::content_pipeline::cook_platform_bundle;
use k::platform_launch::{build_launcher, verify_launcher, LaunchArtifact};
use std::collections::BTreeMap;

fn target(platform: Platform) -> PlatformTarget {
    PlatformTarget::new(
        "demo", platform,
        vec!["assets/mesh.bin".to_string(), "assets/tex.bin".to_string()],
    ).unwrap()
}

fn sources() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("assets/mesh.bin".to_string(), b"mesh".to_vec()),
        ("assets/tex.bin".to_string(), b"texture".to_vec()),
    ])
}

#[test]
fn launchers_are_platform_specific_and_byte_stable() {
    let win = build_launcher(Platform::Windows, "demo").unwrap();
    let linux = build_launcher(Platform::Linux, "demo").unwrap();
    let web = build_launcher(Platform::Web, "demo").unwrap();
    assert_eq!(win.path, "run.cmd");
    assert_eq!(linux.path, "run.sh");
    assert_eq!(web.path, "index.html");
    assert_eq!(win, build_launcher(Platform::Windows, "demo").unwrap());
    assert_ne!(win.bytes, linux.bytes);
    assert_ne!(linux.bytes, web.bytes);
    assert!(win.bytes.starts_with(b"@echo off"));
    assert!(linux.bytes.starts_with(b"#!/bin/sh"));
    assert!(web.bytes.starts_with(b"<!doctype html>"));
    assert_eq!(win.sha256.len(), 64);
    assert!(build_launcher(Platform::Web, "").is_err());
}

#[test]
fn launcher_integrity_verification() {
    let artifact = build_launcher(Platform::Linux, "demo").unwrap();
    let report = verify_launcher(&artifact).unwrap();
    assert_eq!(report["platform"], "linux");
    assert_eq!(report["valid"], true);
    assert_eq!(report, verify_launcher(&artifact).unwrap());
    let corrupt = LaunchArtifact {
        bytes: Vec::new(), ..artifact.clone()
    };
    assert!(verify_launcher(&corrupt).is_err());
    let wrong_hash = LaunchArtifact {
        sha256: "bad".to_string(), ..artifact
    };
    assert!(verify_launcher(&wrong_hash).is_err());
}

#[test]
fn package_carries_real_launcher_payload() {
    for platform in [Platform::Windows, Platform::Linux, Platform::Web] {
        let package = package_for_platform(&target(platform), &sources(), "v1").unwrap();
        let launcher = build_launcher(platform, "v1").unwrap();
        assert!(package.files.iter().any(|file| file.path == launcher.path
            && file.bytes == launcher.bytes && file.digest == launcher.sha256));
        let report = k::content_build::verify_package_launch(&package).unwrap();
        assert_eq!(report["valid"], true);
        assert_eq!(report["platform"], platform.as_str());
    }
}

#[test]
fn pipeline_writes_and_verifies_launcher() {
    let dir = std::env::temp_dir().join(format!("keystone_launch_{}", std::process::id()));
    let package = cook_platform_bundle(&target(Platform::Linux), &sources(), "v1", &dir).unwrap();
    let launcher = build_launcher(Platform::Linux, "v1").unwrap();
    assert_eq!(std::fs::read(dir.join(&launcher.path)).unwrap(), launcher.bytes);
    let report = k::content_pipeline::verify_bundle_launch(&dir, &package).unwrap();
    assert_eq!(report["valid"], true);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(windows)]
#[test]
fn host_launches_windows_bundle() {
    let dir = std::env::temp_dir().join(format!("keystone_host_launch_{}", std::process::id()));
    cook_platform_bundle(&target(Platform::Windows), &sources(), "v1", &dir).unwrap();
    let output = std::process::Command::new("cmd")
        .args(["/c", dir.join("run.cmd").to_string_lossy().as_ref()])
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("v1"));
    let _ = std::fs::remove_dir_all(dir);
}
