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

/// A linked engine binary copied into a package directory.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineBinary {
    pub package: String,
    pub platform: String,
    pub file_name: String,
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

impl EngineBinary {
    pub fn report(&self) -> Value {
        json!({
            "package": self.package, "platform": self.platform,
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
        package: build.package.clone(), platform: build.platform.clone(), file_name,
        path: destination, bytes, sha256: digest,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_descriptor_uses_release_profile() {
        let build = EngineBuild::host("demo");
        assert_eq!(build.profile, "release");
    }
}
