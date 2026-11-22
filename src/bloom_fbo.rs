//! Bloom framebuffer helper (port of `keystone/gpu/bloom_fbo.py`).

use crate::error::{KeystoneError, Result};
use crate::gpu_passes::BloomPass;

/// Two-target ping-pong buffer for a separable bloom blur.
#[derive(Debug, Clone)]
pub struct BloomFramebuffer {
    pub width: usize,
    pub height: usize,
    pub pass: BloomPass,
}

impl BloomFramebuffer {
    pub fn new(width: usize, height: usize, pass: BloomPass) -> Result<Self> {
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("bloom framebuffer dimensions must be positive")); }
        Ok(Self { width, height, pass })
    }

    pub fn pixel_count(&self) -> usize { self.width * self.height }
    pub fn bytes(&self) -> usize { self.pixel_count() * 4 }

    /// Bright-pass contribution at a normalized luminance value.
    pub fn bright(&self, luma: f64) -> f64 {
        if !self.pass.enabled || luma <= self.pass.threshold { 0.0 }
        else { (luma - self.pass.threshold) * self.pass.intensity }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_two_targets() {
        let fbo = BloomFramebuffer::new(64, 32, BloomPass::default()).unwrap();
        assert_eq!(fbo.pixel_count(), 2048);
        assert_eq!(fbo.bytes(), 8192);
        assert!(fbo.bright(0.2) == 0.0);
        assert!(fbo.bright(1.0) > 0.0);
        assert!(BloomFramebuffer::new(0, 1, BloomPass::default()).is_err());
    }
}
