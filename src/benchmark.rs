//! Measured frame-time / throughput benchmark for the deterministic renderer.
//!
//! This is an opt-in tooling path (CLI `bench`), never a unit test: timing is
//! wall-clock and therefore not deterministic. It produces the FPS numbers
//! required by `reports/keystone-parity-benchmark-2026-11-22.md`.

use crate::error::{KeystoneError, Result};
use crate::math3d::Mat4;
use crate::render::{render_mesh_matrix, Framebuffer};
use serde_json::{json, Value};
use std::time::Instant;

/// Benchmark configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameBenchmark {
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub meshes: u32,
}

impl FrameBenchmark {
    pub fn new(frames: u32, width: u32, height: u32, meshes: u32) -> Result<Self> {
        if frames == 0 || width == 0 || height == 0 || meshes == 0 {
            return Err(KeystoneError::invalid("benchmark dimensions and counts must be positive"));
        }
        if frames > 10_000 || meshes > 10_000 {
            return Err(KeystoneError::invalid("benchmark counts are capped at 10000"));
        }
        Ok(Self { frames, width, height, meshes })
    }

    /// Render `frames` frames of `meshes` cubes with the software path.
    pub fn run_software(&self) -> Result<BenchmarkResult> {
        let mesh = crate::primitives::cube_default();
        let camera = crate::scene::Camera::default();
        let view_projection = camera.projection()? * camera.view()?;
        let mut frame = Framebuffer::new(self.width as usize, self.height as usize);
        let started = Instant::now();
        for frame_index in 0..self.frames {
            frame.clear([12, 16, 24]);
            for mesh_index in 0..self.meshes {
                let angle = (frame_index + mesh_index) as f64 * 0.01;
                let x = (mesh_index % 10) as f64 * 0.6 - 2.7;
                let y = (mesh_index / 10) as f64 * 0.6 - 1.2;
                let model = Mat4::translation(x, y, -5.0) * Mat4::rotation_y(angle);
                render_mesh_matrix(
                    &mut frame, &mesh, &model, &view_projection, [200, 160, 90],
                )?;
            }
        }
        let elapsed = started.elapsed();
        let total_ms = elapsed.as_secs_f64() * 1000.0;
        let avg_ms = total_ms / self.frames as f64;
        Ok(BenchmarkResult {
            frames: self.frames, width: self.width, height: self.height,
            meshes: self.meshes, total_ms, avg_ms,
            fps: if elapsed.as_secs_f64() > 0.0 {
                self.frames as f64 / elapsed.as_secs_f64()
            } else { 0.0 },
        })
    }
}

/// Measured result; FPS is derived from total wall-clock time.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchmarkResult {
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub meshes: u32,
    pub total_ms: f64,
    pub avg_ms: f64,
    pub fps: f64,
}

impl BenchmarkResult {
    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "backend": "software",
            "frames": self.frames,
            "resolution": [self.width, self.height],
            "meshes": self.meshes,
            "total_ms": self.total_ms,
            "avg_frame_ms": self.avg_ms,
            "fps": self.fps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_benchmark_produces_measurements() {
        let config = FrameBenchmark::new(2, 32, 32, 1).unwrap();
        let result = config.run_software().unwrap();
        assert_eq!(result.frames, 2);
        assert!(result.total_ms >= 0.0 && result.avg_ms >= 0.0 && result.fps >= 0.0);
        assert_eq!(result.to_json()["backend"], "software");
        assert!(FrameBenchmark::new(0, 32, 32, 1).is_err());
    }
}
