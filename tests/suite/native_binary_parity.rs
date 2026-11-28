//! Deterministic native PE/ELF launcher binary contracts.

use keystone as k;
use k::native_binary::{build_native_launcher, NativeFormat, NativeLauncher};
use std::collections::BTreeMap;

fn pe() -> NativeLauncher { build_native_launcher(NativeFormat::Pe, "demo").unwrap() }
fn elf() -> NativeLauncher { build_native_launcher(NativeFormat::Elf, "demo").unwrap() }

#[test]
fn native_formats_validate() {
    assert_eq!(NativeFormat::from_str("pe").unwrap(), NativeFormat::Pe);
    assert_eq!(NativeFormat::from_str("elf").unwrap(), NativeFormat::Elf);
    assert_eq!(NativeFormat::Pe.as_str(), "pe");
    assert!(NativeFormat::from_str("wasm").is_err());
    assert!(build_native_launcher(NativeFormat::Pe, "").is_err());
}

#[test]
fn pe_binary_has_valid_headers_and_is_byte_stable() {
    let binary = pe();
    assert_eq!(&binary.bytes[0..2], b"MZ");
    let pe_offset = u32::from_le_bytes(binary.bytes[0x3c..0x40].try_into().unwrap()) as usize;
    assert_eq!(&binary.bytes[pe_offset..pe_offset + 4], b"PE\0\0");
    let machine = u16::from_le_bytes(binary.bytes[pe_offset + 4..pe_offset + 6].try_into().unwrap());
    assert_eq!(machine, 0x8664);
    assert_eq!(binary.bytes.len(), 0x400);
    assert_eq!(binary, pe());
    assert_eq!(binary.sha256.len(), 64);
    let report = k::native_binary::verify_native(&binary).unwrap();
    assert_eq!(report["platform"], "pe");
    assert_eq!(report["valid"], true);
}

#[test]
fn elf_binary_has_valid_headers_and_is_byte_stable() {
    let binary = elf();
    assert_eq!(&binary.bytes[0..4], b"\x7fELF");
    assert_eq!(binary.bytes[4], 2);
    assert_eq!(binary.bytes[5], 1);
    let machine = u16::from_le_bytes(binary.bytes[18..20].try_into().unwrap());
    assert_eq!(machine, 62);
    assert_eq!(binary, elf());
    assert_ne!(binary.bytes, pe().bytes);
    let report = k::native_binary::verify_native(&binary).unwrap();
    assert_eq!(report["platform"], "elf");
    assert_eq!(report["valid"], true);
}

#[test]
fn verification_rejects_corrupt_binaries() {
    let mut binary = pe();
    binary.bytes = Vec::new();
    assert!(k::native_binary::verify_native(&binary).is_err());
    let mut binary = pe();
    binary.sha256 = "bad".to_string();
    assert!(k::native_binary::verify_native(&binary).is_err());
}

#[test]
fn packages_carry_native_executable() {
    let package = k::content_build::package_for_platform(
        &k::content_build::PlatformTarget::new(
            "demo", k::content_build::Platform::Windows, vec!["assets/mesh.bin".to_string()]).unwrap(),
        &BTreeMap::from([("assets/mesh.bin".to_string(), b"mesh".to_vec())]),
        "v1",
    ).unwrap();
    let binary = pe();
    assert!(package.files.iter().any(|file| file.path == "run.exe"
        && file.bytes == binary.bytes && file.digest == binary.sha256));
    assert_eq!(package.manifest["native_sha256"], binary.sha256);
    assert_eq!(k::content_build::verify_package_native(&package).unwrap()["valid"], true);
}

#[cfg(windows)]
#[test]
fn host_executes_compiled_pe_launcher() {
    let dir = std::env::temp_dir().join(format!("keystone_native_{}", std::process::id()));
    let report = k::native_binary::write_and_probe(&pe(), &dir).unwrap();
    assert_eq!(report["exit_code"], 0);
    let _ = std::fs::remove_dir_all(dir);
}
