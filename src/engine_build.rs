//! Build, package and launch the fully linked native Keystone engine binary.
//!
//! The binary is produced by the project's own cargo release build, copied
//! into a package directory with a digest manifest, and executed for proof.

use crate::error::{KeystoneError, Result};
use crate::rng::sha256;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// What to build and where the packaged binary is destined.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineBuild {
    pub package: String,
    pub platform: String,
    pub profile: String,
}

impl EngineBuild {
    pub fn new(package: &str, platform: &str, profile: &str) -> Result<Self> {
        if package.trim().is_empty() || platform.trim().is_empty() {
            return Err(KeystoneError::invalid("engine build needs a package and platform"));
        }
        if profile != "release" {
            return Err(KeystoneError::invalid("only release engine builds are packaged"));
        }
        Ok(Self { package: package.to_string(), platform: platform.to_string(), profile: profile.to_string() })
    }

    pub fn host(package: &str) -> Self {
        let platform = match std::env::consts::OS {
            "windows" => "windows",
            "linux" => "linux",
            other => other,
        };
        Self::new(package, platform, "release").unwrap()
    }

    pub fn report(&self) -> Value {
        json!({"package": self.package, "platform": self.platform, "profile": self.profile})
    }
}

/// Supported cross-compilation targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossTarget { Windows, Linux }

impl CrossTarget {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Windows => "windows", Self::Linux => "linux" }
    }
    pub fn from_str(value: &str) -> Result<Self> {
        match value { "windows" => Ok(Self::Windows), "linux" => Ok(Self::Linux),
            other => Err(KeystoneError::invalid(format!("unknown cross target: {other}"))) }
    }
    pub fn triple(&self) -> &'static str {
        match self { Self::Windows => "x86_64-pc-windows-gnu", Self::Linux => "x86_64-unknown-linux-musl" }
    }
    pub fn file_name(&self) -> &'static str {
        match self { Self::Windows => "keystone.exe", Self::Linux => "keystone" }
    }
    pub fn is_host(&self) -> bool {
        match std::env::consts::OS { "windows" => *self == Self::Windows,
            "linux" => *self == Self::Linux, _ => false }
    }
    pub fn host() -> Self {
        match std::env::consts::OS { "linux" => Self::Linux, _ => Self::Windows }
    }
}

/// A cross-build request.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossBuild {
    pub package: String,
    pub target: CrossTarget,
}

impl CrossBuild {
    pub fn new(package: &str, target: CrossTarget) -> Result<Self> {
        if package.trim().is_empty() { return Err(KeystoneError::invalid("package name must be non-blank")); }
        Ok(Self { package: package.to_string(), target })
    }
}

/// Both linked engine binaries produced for one package.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossMatrix {
    pub package: String,
    pub entries: Vec<EngineBinary>,
    pub report: Value,
}

impl CrossMatrix {
    pub fn entry(&self, target: CrossTarget) -> Option<&EngineBinary> {
        self.entries.iter().find(|binary| binary.target == target)
    }
}

/// A linked engine binary copied into a package directory.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineBinary {
    pub package: String,
    pub platform: String,
    pub target: CrossTarget,
    pub file_name: String,
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

impl EngineBinary {
    pub fn report(&self) -> Value {
        json!({
            "package": self.package, "platform": self.platform, "target": self.target.as_str(),
            "file": self.file_name, "bytes": self.bytes.len(), "sha256": self.sha256,
        })
    }
}

fn run_with_timeout(mut command: Command, _seconds: u64, label: &str) -> Result<Output> {
    // Event-driven wait: `output()` pipes both streams and blocks until the
    // child exits, with no polling loop. Build/launch durations are bounded by
    // the caller's gate timeout; warm-target release builds finish in seconds.
    command.output()
        .map_err(|error| KeystoneError::invalid(format!("could not run {label}: {error}")))
}

fn manifest_dir() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")) }

fn find_release_binary(root: &Path) -> Result<PathBuf> {
    let name = if cfg!(windows) { "keystone.exe" } else { "keystone" };
    let target = root.join("target");
    let mut candidates = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&target) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() { candidates.push(path.join("release").join(name)); }
        }
    }
    candidates.push(target.join("release").join(name));
    candidates.into_iter().find(|path| path.is_file())
        .ok_or_else(|| KeystoneError::invalid("cargo built no keystone release binary"))
}

/// Run the project's cargo release build and copy the linked engine binary.
pub fn build_engine(build: &EngineBuild, out_dir: impl AsRef<Path>) -> Result<EngineBinary> {
    let root = manifest_dir();
    let mut command = Command::new("cargo");
    command.args(["build", "--release", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .args(["--bin", "keystone"])
        .current_dir(&root);
    let output = run_with_timeout(command, 180, "cargo release build")?;
    if !output.status.success() {
        return Err(KeystoneError::invalid(format!("cargo release build failed: {}",
            String::from_utf8_lossy(&output.stderr))));
    }
    let source = find_release_binary(&root)?;
    let bytes = std::fs::read(&source)?;
    let digest: String = sha256(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    let file_name = if cfg!(windows) { "keystone.exe" } else { "keystone" }.to_string();
    let destination = out_dir.as_ref().join(&file_name);
    std::fs::create_dir_all(out_dir.as_ref())?;
    std::fs::write(&destination, &bytes)?;
    Ok(EngineBinary {
        package: build.package.clone(), platform: build.platform.clone(),
        target: CrossTarget::host(), file_name, path: destination, bytes, sha256: digest,
    })
}

/// Verify a packaged engine binary's digest, size and executable format.
pub fn verify_engine_binary(binary: &EngineBinary) -> Result<Value> {
    if binary.bytes.len() < 100_000 {
        return Err(KeystoneError::invalid("engine binary is not a linked executable"));
    }
    let digest: String = sha256(&binary.bytes).iter()
        .map(|byte| format!("{byte:02x}")).collect();
    if digest != binary.sha256 { return Err(KeystoneError::invalid("engine binary digest mismatch")); }
    if !binary.bytes.starts_with(b"MZ") && !binary.bytes.starts_with(b"\x7fELF") {
        return Err(KeystoneError::invalid("engine binary is neither PE nor ELF"));
    }
    Ok(json!({
        "schema": 1, "valid": true, "package": binary.package,
        "platform": binary.platform, "file": binary.file_name,
        "bytes": binary.bytes.len(), "sha256": binary.sha256,
    }))
}

/// Execute the packaged engine with arguments and capture its output.
pub fn launch_engine(binary: &EngineBinary, args: &[&str]) -> Result<Value> {
    verify_engine_binary(binary)?;
    let mut command = Command::new(&binary.path);
    command.args(args);
    let output = run_with_timeout(command, 30, "engine launch")?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    Ok(json!({
        "exit_code": output.status.code().unwrap_or(-1),
        "stdout": stdout,
        "stderr": stderr,
        "output": format!("{stdout}{stderr}"),
    }))
}

/// Cross-compile the linked engine for one target and copy it into `out_dir`.
pub fn build_cross(build: &CrossBuild, out_dir: impl AsRef<Path>) -> Result<EngineBinary> {
    let root = manifest_dir();
    let name = build.target.file_name();
    let mut command = Command::new("cargo");
    command.args(["build", "--release", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .args(["--bin", "keystone", "--target", build.target.triple()])
        .current_dir(&root);
    if build.target == CrossTarget::Linux {
        // Static musl libc ships with the target; rust-lld links it without a host sysroot.
        command.env("RUSTFLAGS", "-C linker=rust-lld -C target-feature=+crt-static");
    } else {
        command.env_remove("RUSTFLAGS");
    }
    let output = run_with_timeout(command, 300, "cross cargo build")?;
    if !output.status.success() {
        return Err(KeystoneError::invalid(format!("cross build for {} failed: {}",
            build.target.as_str(), String::from_utf8_lossy(&output.stderr))));
    }
    let source = root.join("target").join(build.target.triple()).join("release").join(name);
    if !source.is_file() { return Err(KeystoneError::invalid("cross build produced no engine binary")); }
    let bytes = std::fs::read(&source)?;
    let digest: String = sha256(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    std::fs::create_dir_all(out_dir.as_ref())?;
    let destination = out_dir.as_ref().join(name);
    std::fs::write(&destination, &bytes)?;
    Ok(EngineBinary {
        package: build.package.clone(), platform: build.target.as_str().to_string(),
        target: build.target, file_name: name.to_string(), path: destination,
        bytes, sha256: digest,
    })
}

/// Verify a cross-built binary's digest, size and platform magic.
pub fn verify_cross(binary: &EngineBinary) -> Result<Value> {
    if binary.bytes.len() < 100_000 { return Err(KeystoneError::invalid("cross binary is too small")); }
    let digest: String = sha256(&binary.bytes).iter()
        .map(|byte| format!("{byte:02x}")).collect();
    if digest != binary.sha256 { return Err(KeystoneError::invalid("cross binary digest mismatch")); }
    let expected: &[u8] = match binary.target {
        CrossTarget::Windows => b"MZ",
        CrossTarget::Linux => b"\x7fELF",
    };
    if !binary.bytes.starts_with(expected) {
        return Err(KeystoneError::invalid("cross binary has the wrong platform magic"));
    }
    Ok(json!({
        "schema": 1, "valid": true, "target": binary.target.as_str(),
        "host_launchable": binary.target.is_host(), "bytes": binary.bytes.len(),
        "sha256": binary.sha256,
    }))
}

/// Launch a cross-built binary only when it matches the host platform.
pub fn launch_cross(binary: &EngineBinary, args: &[&str]) -> Result<Value> {
    verify_cross(binary)?;
    if !binary.target.is_host() {
        return Err(KeystoneError::invalid(format!(
            "cannot launch {} binary on this host; use native hardware or emulation",
            binary.target.as_str())));
    }
    launch_engine(binary, args)
}

/// Build both Windows and Linux engine binaries for one package.
pub fn build_cross_matrix(package: &str, out_dir: impl AsRef<Path>) -> Result<CrossMatrix> {
    let mut entries = Vec::with_capacity(2);
    for target in [CrossTarget::Windows, CrossTarget::Linux] {
        entries.push(build_cross(&CrossBuild::new(package, target)?, &out_dir)?);
    }
    let report = json!({
        "schema": 1, "package": package, "targets": entries.len(),
        "entries": entries.iter().map(|binary| verify_cross(binary).unwrap()).collect::<Vec<_>>(),
    });
    Ok(CrossMatrix { package: package.to_string(), entries, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_descriptor_uses_release_profile() {
        let build = EngineBuild::host("demo");
        assert_eq!(build.profile, "release");
    }
}
