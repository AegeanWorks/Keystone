//! Fully linked native Keystone engine executable contracts.

use keystone as k;
use k::engine_build::{build_engine, launch_engine, verify_engine_binary, EngineBuild};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("keystone_engine_exe_{}_{}", label, std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn engine_build_descriptor_is_validated() {
    let build = EngineBuild::host("demo");
    assert_eq!(build.package, "demo");
    assert_eq!(build.profile, "release");
    assert!(!build.platform.is_empty());
    assert!(EngineBuild::new("", "windows", "release").is_err());
    assert!(EngineBuild::new("demo", "windows", "debug").is_err());
    assert!(!build.report()["platform"].is_null());
}

#[test]
fn real_engine_binary_builds_verifies_and_launches() {
    let dir = temp_dir("build");
    let build = EngineBuild::host("demo");
    let binary = build_engine(&build, &dir).unwrap();
    assert!(binary.bytes.len() > 100_000, "linked engine binary must be substantial");
    assert_eq!(binary.sha256.len(), 64);
    let report = verify_engine_binary(&binary).unwrap();
    assert_eq!(report["valid"], true);
    assert_eq!(report["package"], "demo");
    assert!(binary.bytes.starts_with(b"MZ") || binary.bytes.starts_with(b"\x7fELF"));
    let launched = launch_engine(&binary, &["--help"]).unwrap();
    assert_eq!(launched["exit_code"], 0);
    let output = launched["output"].as_str().unwrap();
    assert!(output.contains("Keystone (Rust) 0.46.0"));
    assert!(output.contains("--describe"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn packaged_engine_manifest_matches_binary() {
    let dir = temp_dir("package");
    let binary = k::content_pipeline::package_engine_executable("demo", &dir).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("engine-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["sha256"], binary.sha256);
    assert_eq!(manifest["platform"], binary.platform);
    assert!(dir.join(&binary.file_name).exists());
    let launched = launch_engine(&binary, &["--version"]).unwrap();
    assert_eq!(launched["exit_code"], 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn verification_rejects_truncated_binary() {
    let dir = temp_dir("truncated");
    let mut binary = build_engine(&EngineBuild::host("demo"), &dir).unwrap();
    binary.bytes = b"MZ".to_vec();
    assert!(verify_engine_binary(&binary).is_err());
    let _ = std::fs::remove_dir_all(dir);
}
