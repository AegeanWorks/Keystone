//! Cross-compiled Windows PE and Linux ELF engine packaging contracts.

use keystone as k;
use k::engine_build::{
    build_cross, build_cross_matrix, launch_cross, verify_cross, CrossBuild, CrossTarget,
};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("keystone_cross_engine_{}_{}", label, std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn cross_targets_validate_and_describe_binaries() {
    assert_eq!(CrossTarget::from_str("windows").unwrap(), CrossTarget::Windows);
    assert_eq!(CrossTarget::from_str("linux").unwrap(), CrossTarget::Linux);
    assert_eq!(CrossTarget::Windows.as_str(), "windows");
    assert_eq!(CrossTarget::Linux.triple(), "x86_64-unknown-linux-musl");
    assert_eq!(CrossTarget::Windows.file_name(), "keystone.exe");
    assert_eq!(CrossTarget::Linux.file_name(), "keystone");
    assert!(CrossTarget::from_str("macos").is_err());
    assert!(CrossBuild::new("", CrossTarget::Windows).is_err());
}

#[test]
fn cross_matrix_builds_both_linked_binaries() {
    let dir = temp_dir("matrix");
    let matrix = build_cross_matrix("demo", &dir).unwrap();
    let windows = matrix.entry(CrossTarget::Windows).unwrap();
    let linux = matrix.entry(CrossTarget::Linux).unwrap();
    assert!(windows.bytes.starts_with(b"MZ"));
    assert!(linux.bytes.starts_with(b"\x7fELF"));
    assert!(windows.bytes.len() > 100_000 && linux.bytes.len() > 100_000);
    assert_eq!(windows.sha256.len(), 64);
    assert_eq!(linux.sha256.len(), 64);
    assert_ne!(windows.sha256, linux.sha256);
    assert_eq!(matrix.report, matrix.report);
    assert_eq!(matrix.report["targets"], 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cross_verification_and_host_appropriate_launch() {
    let dir = temp_dir("launch");
    let matrix = build_cross_matrix("demo", &dir).unwrap();
    for target in [CrossTarget::Windows, CrossTarget::Linux] {
        let binary = matrix.entry(target).unwrap();
        let report = verify_cross(binary).unwrap();
        assert_eq!(report["valid"], true);
        assert_eq!(report["target"], target.as_str());
        assert_eq!(report["host_launchable"], target.is_host());
        if target.is_host() {
            let launched = launch_cross(binary, &["--version"]).unwrap();
            assert_eq!(launched["exit_code"], 0);
            assert!(launched["output"].as_str().unwrap().contains("0.46.0"));
        } else {
            assert!(launch_cross(binary, &["--version"]).is_err());
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cross_digests_reject_corruption() {
    let dir = temp_dir("digest");
    let mut binary = build_cross(&CrossBuild::new("demo", CrossTarget::Linux).unwrap(), &dir).unwrap();
    binary.bytes = b"\x7fELF".to_vec();
    assert!(verify_cross(&binary).is_err());
    let mut binary = build_cross(&CrossBuild::new("demo", CrossTarget::Windows).unwrap(), &dir).unwrap();
    binary.sha256 = "bad".to_string();
    assert!(verify_cross(&binary).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pipeline_packages_cross_targets_with_manifests() {
    let dir = temp_dir("pipeline");
    let matrix = k::content_pipeline::package_cross_engine("demo", &dir).unwrap();
    assert_eq!(matrix.entries.len(), 2);
    for entry in &matrix.entries {
        let manifest_name = format!("engine-{}.json", entry.target.as_str());
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(manifest_name)).unwrap()).unwrap();
        assert_eq!(manifest["sha256"], entry.sha256);
        assert!(dir.join(&entry.file_name).exists());
    }
    let _ = std::fs::remove_dir_all(dir);
}
