//! Documented parity layer for the Python OpenGL 3.3 backend.
//!
//! The Rust port renders headlessly through `Framebuffer` rather than GLFW +
//! OpenGL. This module mirrors the stateful parts of `GLContext` so callers can
//! verify that a window-independent run reaches the same state transitions.
//! See `GPU_PARITY.md` for the full call-by-call mapping.

use crate::error::{KeystoneError, Result};
use crate::gpu::RenderContext;
use serde_json::{json, Value};

/// A deterministic snapshot of window/context state after a session.
#[derive(Debug, Clone, PartialEq)]
pub struct GlStateReport {
    pub width: usize,
    pub height: usize,
    pub title: String,
    pub captured: bool,
    pub close_requested: bool,
    pub version: String,
    pub required_version: (u32, u32),
}

/// Validate a version string exactly like `require_opengl_33`.
pub fn require_opengl_33(version: &str) -> Result<(u32, u32)> {
    let numbers: Vec<u32> = version.chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>().split('.')
        .filter_map(|part| part.parse::<u32>().ok()).collect();
    let parsed = (numbers.first().copied().unwrap_or(0), numbers.get(1).copied().unwrap_or(0));
    if parsed < (3, 3) {
        return Err(KeystoneError::invalid(format!(
            "OpenGL 3.3 is required, but the driver reports '{}'.",
            if version.is_empty() { "unknown" } else { version }
        )));
    }
    Ok(parsed)
}

/// Drive a render context through a normal lifecycle and report its state.
pub fn lifecycle_report(context: &RenderContext) -> GlStateReport {
    GlStateReport {
        width: context.width,
        height: context.height,
        title: context.title.clone(),
        captured: context.captured(),
        close_requested: context.should_close(),
        version: context.version().to_string(),
        required_version: (3, 3),
    }
}

impl GlStateReport {
    pub fn to_json(&self) -> Value {
        json!({
            "width": self.width, "height": self.height, "title": self.title,
            "captured": self.captured, "close_requested": self.close_requested,
            "version": self.version,
            "required_version": [self.required_version.0, self.required_version.1],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_python_version_gate() {
        assert_eq!(require_opengl_33("OpenGL 4.6 Core Profile").unwrap(), (4, 6));
        assert_eq!(require_opengl_33("3.3").unwrap(), (3, 3));
        assert!(require_opengl_33("2.1").is_err());
        assert!(require_opengl_33("").is_err());
    }

    #[test]
    fn reports_lifecycle_state() {
        let mut context = RenderContext::new(960, 540, "Keystone").unwrap();
        context.set_cursor_captured(true);
        let report = lifecycle_report(&context);
        assert_eq!(report.width, 960);
        assert_eq!(report.height, 540);
        assert!(report.captured);
        assert_eq!(report.required_version, (3, 3));
        assert_eq!(report.to_json()["title"], "Keystone");
        context.request_close();
        assert!(lifecycle_report(&context).close_requested);
    }
}
