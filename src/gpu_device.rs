//! Opt-in GPU device tier (`--features gpu`).
//!
//! The default engine remains headless and deterministic. This module defines
//! the pluggable device boundary and ships a software implementation; a real
//! wgpu backend can implement [`GpuDevice`] without changing engine code. No
//! GPU dependency is compiled unless the `gpu` feature is enabled.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Backend kind reported by a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBackend {
    /// Deterministic CPU fallback, always available.
    Software,
    /// Native GPU device (a future wgpu-backed implementation).
    Native,
}

impl GpuBackend {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Software => "software", Self::Native => "native" }
    }
}

/// A render pipeline description passed to the device.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineDesc {
    pub name: String,
    pub vertex_entry: String,
    pub fragment_entry: String,
}

impl PipelineDesc {
    pub fn new(name: &str, vertex_entry: &str, fragment_entry: &str) -> Result<Self> {
        if name.trim().is_empty() || vertex_entry.trim().is_empty() || fragment_entry.trim().is_empty() {
            return Err(KeystoneError::invalid("pipeline descriptors need non-blank names and entry points"));
        }
        Ok(Self {
            name: name.to_string(), vertex_entry: vertex_entry.to_string(),
            fragment_entry: fragment_entry.to_string(),
        })
    }
}

/// A handle returned when a pipeline is compiled.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineHandle {
    pub id: u64,
    pub backend: GpuBackend,
}

/// Device information reported by enumeration.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    pub backend: GpuBackend,
}

/// Pluggable rendering device.
pub trait GpuDevice {
    fn info(&self) -> &DeviceInfo;
    fn create_pipeline(&mut self, desc: &PipelineDesc) -> Result<PipelineHandle>;
}

/// Software implementation: compiles descriptors deterministically and routes
/// drawing through the existing `render` module.
#[derive(Debug, Clone)]
pub struct SoftwareGpuDevice {
    info: DeviceInfo,
    next_id: u64,
}

impl Default for SoftwareGpuDevice {
    fn default() -> Self {
        Self {
            info: DeviceInfo { name: "Keystone Software Rasterizer".to_string(), backend: GpuBackend::Software },
            next_id: 0,
        }
    }
}

impl GpuDevice for SoftwareGpuDevice {
    fn info(&self) -> &DeviceInfo { &self.info }

    fn create_pipeline(&mut self, _desc: &PipelineDesc) -> Result<PipelineHandle> {
        // The software backend needs no compiled shader; descriptors are
        // validated by `PipelineDesc::new` before reaching the device.
        self.next_id += 1;
        Ok(PipelineHandle { id: self.next_id, backend: GpuBackend::Software })
    }
}

/// Enumerate available devices. The software device is always present, so the
/// tier works on machines without a GPU driver.
pub fn enumerate() -> Vec<DeviceInfo> {
    vec![SoftwareGpuDevice::default().info().clone()]
}

/// Machine-readable device report for tooling and CLI output.
pub fn report() -> Value {
    json!({
        "schema": 1,
        "feature": "gpu",
        "devices": enumerate().iter().map(|device| json!({
            "name": device.name, "backend": device.backend.as_str(),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_device_is_always_available() {
        let devices = enumerate();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].backend, GpuBackend::Software);
        assert_eq!(report()["devices"][0]["backend"], "software");
    }

    #[test]
    fn pipelines_get_deterministic_handles() {
        let mut device = SoftwareGpuDevice::default();
        let desc = PipelineDesc::new("main", "vs_main", "fs_main").unwrap();
        let first = device.create_pipeline(&desc).unwrap();
        assert_eq!(first.id, 1);
        assert_eq!(first.backend, GpuBackend::Software);
        assert_eq!(device.create_pipeline(&desc).unwrap().id, 2);
        assert!(PipelineDesc::new("", "vs", "fs").is_err());
    }
}
