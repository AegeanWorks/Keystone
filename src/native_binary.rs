//! Deterministic native launcher binaries: a minimal x86-64 PE and ELF64.
//!
//! No linker is invoked; headers and a tiny exit-0 stub are emitted as fixed
//! byte layouts so identical inputs always produce identical executables.

use crate::error::{KeystoneError, Result};
use crate::rng::sha256;
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFormat { Pe, Elf }

impl NativeFormat {
    pub fn as_str(&self) -> &'static str { match self { Self::Pe => "pe", Self::Elf => "elf" } }
    pub fn from_str(value: &str) -> Result<Self> {
        match value { "pe" => Ok(Self::Pe), "elf" => Ok(Self::Elf),
            other => Err(KeystoneError::invalid(format!("unknown native format: {other}"))) }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeLauncher {
    pub label: String,
    pub format: NativeFormat,
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

fn put_u16(out: &mut [u8], offset: usize, value: u16) {
    out[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}
fn put_u32(out: &mut [u8], offset: usize, value: u32) {
    out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn put_u64(out: &mut [u8], offset: usize, value: u64) {
    out[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

const PE_ENTRY: u32 = 0x1000;
const PE_CODE_FILE: usize = 0x200;
const PE_SIZE: usize = 0x400;

fn build_pe(_label: &str) -> Vec<u8> {
    let mut bytes = vec![0u8; PE_SIZE];
    bytes[0] = b'M';
    bytes[1] = b'Z';
    put_u32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    let coff = 0x84;
    put_u16(&mut bytes, coff, 0x8664); // AMD64
    put_u16(&mut bytes, coff + 2, 1); // one section
    put_u16(&mut bytes, coff + 16, 240); // optional header size
    put_u16(&mut bytes, coff + 18, 0x0022); // executable + large address aware
    let optional = coff + 20;
    put_u16(&mut bytes, optional, 0x20b); // PE32+
    put_u32(&mut bytes, optional + 4, 0x200); // size of code
    put_u32(&mut bytes, optional + 16, PE_ENTRY); // entry RVA
    put_u32(&mut bytes, optional + 20, PE_ENTRY); // base of code
    put_u64(&mut bytes, optional + 24, 0x140000000); // image base
    put_u32(&mut bytes, optional + 32, 0x1000); // section alignment
    put_u32(&mut bytes, optional + 36, 0x200); // file alignment
    put_u16(&mut bytes, optional + 40, 6); // OS major
    put_u16(&mut bytes, optional + 48, 6); // subsystem major
    put_u32(&mut bytes, optional + 56, 0x2000); // size of image
    put_u32(&mut bytes, optional + 60, 0x200); // size of headers
    put_u16(&mut bytes, optional + 68, 3); // CUI subsystem
    put_u64(&mut bytes, optional + 72, 0x100000); // stack reserve
    put_u64(&mut bytes, optional + 80, 0x1000); // stack commit
    put_u64(&mut bytes, optional + 88, 0x100000); // heap reserve
    put_u64(&mut bytes, optional + 96, 0x1000); // heap commit
    put_u32(&mut bytes, optional + 108, 16); // data directories
    let section = optional + 240;
    bytes[section..section + 5].copy_from_slice(b".text");
    put_u32(&mut bytes, section + 8, 3); // virtual size
    put_u32(&mut bytes, section + 12, PE_ENTRY); // virtual address
    put_u32(&mut bytes, section + 16, 0x200); // raw size
    put_u32(&mut bytes, section + 20, PE_CODE_FILE as u32); // raw pointer
    put_u32(&mut bytes, section + 36, 0x60000020); // code, execute, read
    // xor eax, eax; ret -> process entry returns 0
    bytes[PE_CODE_FILE..PE_CODE_FILE + 3].copy_from_slice(&[0x31, 0xc0, 0xc3]);
    bytes
}

const ELF_CODE_FILE: usize = 0x1000;

fn build_elf(_label: &str) -> Vec<u8> {
    let code: [u8; 9] = [
        0xb8, 0x3c, 0x00, 0x00, 0x00, // mov eax, 60 (exit)
        0x31, 0xff, // xor edi, edi (status 0)
        0x0f, 0x05, // syscall
    ];
    let mut bytes = vec![0u8; ELF_CODE_FILE + code.len()];
    bytes[0..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2; // 64-bit
    bytes[5] = 1; // little endian
    bytes[6] = 1; // version
    put_u16(&mut bytes, 16, 2); // ET_EXEC
    put_u16(&mut bytes, 18, 62); // x86_64
    put_u32(&mut bytes, 20, 1);
    put_u64(&mut bytes, 24, 0x401000); // entry
    put_u64(&mut bytes, 32, 64); // program header offset
    put_u16(&mut bytes, 52, 64); // ELF header size
    put_u16(&mut bytes, 54, 56); // program header size
    put_u16(&mut bytes, 56, 1); // one program header
    put_u32(&mut bytes, 64, 1); // PT_LOAD
    put_u32(&mut bytes, 68, 5); // read + execute
    put_u64(&mut bytes, 72, ELF_CODE_FILE as u64);
    put_u64(&mut bytes, 80, 0x401000);
    put_u64(&mut bytes, 88, 0x401000);
    put_u64(&mut bytes, 96, code.len() as u64);
    put_u64(&mut bytes, 104, code.len() as u64);
    put_u64(&mut bytes, 112, 0x1000);
    bytes[ELF_CODE_FILE..].copy_from_slice(&code);
    bytes
}

/// Build a deterministic native launcher binary for one platform.
pub fn build_native_launcher(format: NativeFormat, label: &str) -> Result<NativeLauncher> {
    if label.trim().is_empty() { return Err(KeystoneError::invalid("native launcher label must be non-blank")); }
    let bytes = match format { NativeFormat::Pe => build_pe(label), NativeFormat::Elf => build_elf(label) };
    let file_name = match format { NativeFormat::Pe => "run.exe".to_string(), NativeFormat::Elf => "run".to_string() };
    let digest: String = sha256(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(NativeLauncher { label: label.to_string(), format, file_name, bytes, sha256: digest })
}

/// Verify native headers, entry point and payload digest.
pub fn verify_native(launcher: &NativeLauncher) -> Result<Value> {
    if launcher.bytes.is_empty() || launcher.bytes.len() > 4 * 1024 * 1024 {
        return Err(KeystoneError::invalid("native binary has invalid size"));
    }
    let digest: String = sha256(&launcher.bytes).iter()
        .map(|byte| format!("{byte:02x}")).collect();
    if digest != launcher.sha256 { return Err(KeystoneError::invalid("native binary digest mismatch")); }
    let entry = match launcher.format {
        NativeFormat::Pe => {
            if launcher.bytes.len() != PE_SIZE || &launcher.bytes[0..2] != b"MZ" {
                return Err(KeystoneError::invalid("not a minimal PE launcher"));
            }
            let pe = u32::from_le_bytes(launcher.bytes[0x3c..0x40].try_into().unwrap()) as usize;
            if pe + 24 > launcher.bytes.len() || &launcher.bytes[pe..pe + 4] != b"PE\0\0" {
                return Err(KeystoneError::invalid("PE signature missing"));
            }
            let machine = u16::from_le_bytes(launcher.bytes[pe + 4..pe + 6].try_into().unwrap());
            if machine != 0x8664 { return Err(KeystoneError::invalid("PE machine is not AMD64")); }
            let optional = pe + 24;
            let magic = u16::from_le_bytes(launcher.bytes[optional..optional + 2].try_into().unwrap());
            if magic != 0x20b { return Err(KeystoneError::invalid("PE optional header is not PE32+")); }
            u32::from_le_bytes(launcher.bytes[optional + 16..optional + 20].try_into().unwrap()) as u64
        }
        NativeFormat::Elf => {
            if launcher.bytes.len() < ELF_CODE_FILE || &launcher.bytes[0..4] != b"\x7fELF"
                || launcher.bytes[4] != 2 || launcher.bytes[5] != 1 {
                return Err(KeystoneError::invalid("not a minimal ELF64 launcher"));
            }
            let machine = u16::from_le_bytes(launcher.bytes[18..20].try_into().unwrap());
            if machine != 62 { return Err(KeystoneError::invalid("ELF machine is not x86_64")); }
            u64::from_le_bytes(launcher.bytes[24..32].try_into().unwrap())
        }
    };
    if entry == 0 { return Err(KeystoneError::invalid("native entry point is missing")); }
    Ok(json!({
        "schema": 1, "platform": launcher.format.as_str(),
        "file": launcher.file_name, "entry": entry,
        "bytes": launcher.bytes.len(), "sha256": launcher.sha256, "valid": true,
    }))
}

/// Write a native launcher to disk and actually execute it.
pub fn write_and_probe(launcher: &NativeLauncher, out_dir: impl AsRef<Path>) -> Result<Value> {
    verify_native(launcher)?;
    let root = out_dir.as_ref();
    std::fs::create_dir_all(root)?;
    let path = root.join(&launcher.file_name);
    std::fs::write(&path, &launcher.bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    let output = std::process::Command::new(&path).output()
        .map_err(|error| KeystoneError::invalid(format!("native launch failed: {error}")))?;
    Ok(json!({
        "platform": launcher.format.as_str(),
        "exit_code": output.status.code().unwrap_or(-1),
        "stdout_bytes": output.stdout.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binaries_differ_between_formats() {
        assert_ne!(build_pe("demo"), build_elf("demo"));
    }
}
