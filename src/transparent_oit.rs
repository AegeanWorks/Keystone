//! Deterministic weighted-blended order-independent transparency.
//!
//! Fragments are accumulated into a weighted average plus a revealage mask,
//! then resolved over the opaque framebuffer. Sorting by row, column and depth
//! keeps the floating-point reduction order stable across runs.

use crate::error::{KeystoneError, Result};
use crate::render::Framebuffer;
use serde_json::{json, Value};

/// Weight tuning for the accumulation pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OitConfig {
    pub weight_scale: f64,
    pub min_weight: f64,
}

impl Default for OitConfig {
    fn default() -> Self { Self { weight_scale: 0.03, min_weight: 0.01 } }
}

impl OitConfig {
    pub fn new(weight_scale: f64, min_weight: f64) -> Result<Self> {
        if !weight_scale.is_finite() || weight_scale <= 0.0 {
            return Err(KeystoneError::invalid("OIT weight scale must be positive and finite"));
        }
        if !min_weight.is_finite() || min_weight <= 0.0 {
            return Err(KeystoneError::invalid("OIT minimum weight must be positive and finite"));
        }
        Ok(Self { weight_scale, min_weight })
    }

    pub fn report(&self) -> Value {
        json!({ "weight_scale": self.weight_scale, "min_weight": self.min_weight })
    }
}

/// One screen-space transparent sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OitFragment {
    pub x: usize,
    pub y: usize,
    pub color: [u8; 3],
    pub alpha: u8,
    pub depth: f64,
}

impl OitFragment {
    pub fn new(
        x: usize, y: usize, color: [u8; 3], alpha: u8, depth: f64,
    ) -> Result<Self> {
        if !depth.is_finite() || depth < 0.0 {
            return Err(KeystoneError::invalid("OIT fragment depth must be finite and non-negative"));
        }
        Ok(Self { x, y, color, alpha, depth })
    }
}

/// Weighted sum plus revealage mask for one framebuffer.
#[derive(Debug, Clone, PartialEq)]
pub struct OitAccumulator {
    pub width: usize,
    pub height: usize,
    pub accum: Vec<[f64; 4]>,
    pub reveal: Vec<f64>,
}

impl OitAccumulator {
    pub fn new(width: usize, height: usize) -> Self {
        assert!(width > 0 && height > 0, "OIT dimensions must be positive");
        Self {
            width, height,
            accum: vec![[0.0; 4]; width * height],
            reveal: vec![1.0; width * height],
        }
    }

    /// Add one fragment; returns false outside the framebuffer.
    pub fn accumulate(&mut self, fragment: &OitFragment, config: &OitConfig) -> Result<bool> {
        if fragment.x >= self.width || fragment.y >= self.height { return Ok(false); }
        let alpha = fragment.alpha as f64 / 255.0;
        let depth = fragment.depth.clamp(0.0, 1.0);
        let weight = (alpha * config.weight_scale / (1e-4 + depth.powi(4)))
            .clamp(config.min_weight, 1.0);
        let index = fragment.y * self.width + fragment.x;
        for channel in 0..3 {
            self.accum[index][channel] += fragment.color[channel] as f64 * alpha * weight;
        }
        self.accum[index][3] += alpha * weight;
        self.reveal[index] *= 1.0 - alpha;
        Ok(true)
    }

    /// Composite the weighted average over the opaque frame.
    pub fn resolve(&self, opaque: &Framebuffer) -> Result<Framebuffer> {
        if opaque.width != self.width || opaque.height != self.height {
            return Err(KeystoneError::invalid("OIT and opaque framebuffer sizes differ"));
        }
        let mut resolved = opaque.clone();
        for y in 0..self.height {
            for x in 0..self.width {
                let index = y * self.width + x;
                let sum = self.accum[index][3];
                if sum <= 0.0 { continue; }
                let reveal = self.reveal[index].clamp(0.0, 1.0);
                let base = opaque.pixel(x, y);
                let mut pixel = [0u8; 3];
                for channel in 0..3 {
                    let average = self.accum[index][channel] / sum;
                    let value = average * (1.0 - reveal) + base[channel] as f64 * reveal;
                    pixel[channel] = value.round().clamp(0.0, 255.0) as u8;
                }
                resolved.set_pixel(x, y, pixel);
            }
        }
        Ok(resolved)
    }

    pub fn report(&self) -> Value {
        json!({
            "width": self.width, "height": self.height,
            "fragments": self.accum.iter().filter(|a| a[3] > 0.0).count(),
            "revealage": self.reveal.iter().map(|v| (v * 1e6).round() / 1e6)
                .collect::<Vec<_>>(),
        })
    }
}

/// Composite a list of transparent fragments over a frame in stable order.
pub fn composite_transparent(
    frame: &mut Framebuffer, fragments: &[OitFragment], config: &OitConfig,
) -> Result<usize> {
    let mut sorted = fragments.to_vec();
    sorted.sort_by(|a, b| {
        a.y.cmp(&b.y).then(a.x.cmp(&b.x))
            .then(a.depth.total_cmp(&b.depth)).then(a.alpha.cmp(&b.alpha))
    });
    let mut accumulator = OitAccumulator::new(frame.width, frame.height);
    for fragment in &sorted { accumulator.accumulate(fragment, config)?; }
    let resolved = accumulator.resolve(frame)?;
    let mut changed = 0usize;
    for y in 0..frame.height {
        for x in 0..frame.width {
            let pixel = resolved.pixel(x, y);
            if pixel != frame.pixel(x, y) { frame.set_pixel(x, y, pixel); changed += 1; }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_accumulator_preserves_the_opaque_frame() {
        let accumulator = OitAccumulator::new(2, 2);
        let mut opaque = Framebuffer::new(2, 2);
        opaque.clear([10, 20, 30]);
        assert_eq!(accumulator.resolve(&opaque).unwrap().as_rgb(), opaque.as_rgb());
    }

    #[test]
    fn report_is_stable() {
        let mut accumulator = OitAccumulator::new(2, 2);
        accumulator.accumulate(&OitFragment::new(0, 0, [0, 255, 0], 128, 0.5).unwrap(),
            &OitConfig::default()).unwrap();
        assert_eq!(accumulator.report(), accumulator.report());
    }
}
