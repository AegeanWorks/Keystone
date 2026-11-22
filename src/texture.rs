//! Immutable RGBA texture data and deterministic procedural texture sources.
//! Port of `keystone.texture`.

use crate::error::{KeystoneError, Result};
use crate::py_random::PyRandom;
use crate::rng::sha256;

pub const MAX_PATTERN_SIZE: usize = 2048;

fn rgba(color: [f64; 3], label: &str) -> Result<[u8; 4]> {
    if color.iter().any(|channel| !channel.is_finite()) {
        return Err(KeystoneError::invalid(format!("{label} channels must be numbers")));
    }
    let byte = |channel: f64| -> u8 { (channel * 255.0).round().clamp(0.0, 255.0) as u8 };
    Ok([byte(color[0]), byte(color[1]), byte(color[2]), 255])
}

fn blend(first: [u8; 4], second: [u8; 4], amount: f64) -> [u8; 4] {
    let mut out = [0u8; 4];
    for index in 0..4 {
        let a = first[index] as f64;
        let b = second[index] as f64;
        out[index] = (a + (b - a) * amount).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Top-down RGBA8 pixels with a stable name for reports and debugging.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureData {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub name: String,
}

impl TextureData {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>, name: impl Into<String>) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("texture width and height must be positive"));
        }
        let expected = width.checked_mul(height).and_then(|n| n.checked_mul(4))
            .ok_or_else(|| KeystoneError::invalid("texture dimensions overflow"))?;
        if rgba.len() != expected {
            return Err(KeystoneError::invalid(format!(
                "expected {expected} RGBA bytes for {width}x{height}, got {}", rgba.len()
            )));
        }
        Ok(Self { width, height, rgba, name: name.into() })
    }

    /// Load an 8-bit RGB or RGBA PNG from disk.
    pub fn from_png(path: &std::path::Path) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::from_png_bytes(&bytes, path.file_stem().and_then(|s| s.to_str()).unwrap_or("texture"))
    }

    /// Load an 8-bit RGB or RGBA PNG from bytes, converting to RGBA8.
    pub fn from_png_bytes(bytes: &[u8], name: &str) -> Result<Self> {
        let decoder = png::Decoder::new(bytes);
        let mut reader = decoder.read_info().map_err(|error| {
            KeystoneError::invalid(format!("could not read PNG: {error}"))
        })?;
        let mut buffer = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).map_err(|error| {
            KeystoneError::invalid(format!("could not decode PNG frame: {error}"))
        })?;
        let width = info.width as usize;
        let height = info.height as usize;
        let bytes_per_pixel = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            other => return Err(KeystoneError::invalid(format!("unsupported PNG color type: {other:?}"))),
        };
        if info.bit_depth != png::BitDepth::Eight {
            return Err(KeystoneError::invalid("only 8-bit PNG textures are supported"));
        }
        let source = &buffer[..info.buffer_size()];
        let mut rgba = Vec::with_capacity(width * height * 4);
        for pixel in source.chunks_exact(bytes_per_pixel) {
            rgba.push(pixel[0]);
            rgba.push(pixel[1]);
            rgba.push(pixel[2]);
            rgba.push(if bytes_per_pixel == 4 { pixel[3] } else { 255 });
        }
        Self::new(width, height, rgba, name)
    }

    /// SHA-256 of the big-endian dimensions followed by the pixel payload.
    pub fn sha256(&self) -> String {
        let mut data = Vec::with_capacity(8 + self.rgba.len());
        data.extend_from_slice(&(self.width as u32).to_be_bytes());
        data.extend_from_slice(&(self.height as u32).to_be_bytes());
        data.extend_from_slice(&self.rgba);
        sha256(&data).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Build a deterministic checker texture without an image file.
    pub fn checker(
        size: usize, dark: [f64; 3], light: [f64; 3], cell: usize, name: &str,
    ) -> Result<Self> {
        if size == 0 || cell == 0 {
            return Err(KeystoneError::invalid("checker size and cell must be positive"));
        }
        let dark_rgba = rgba(dark, "checker dark")?;
        let light_rgba = rgba(light, "checker light")?;
        let mut pixels = vec![0u8; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let color = if (x / cell + y / cell) % 2 == 0 { light_rgba } else { dark_rgba };
                let offset = (y * size + x) * 4;
                pixels[offset..offset + 4].copy_from_slice(&color);
            }
        }
        Self::new(size, size, pixels, name)
    }

    /// Build a deterministic procedural texture. Presets: cell, grid, panel,
    /// rivets, noise.
    pub fn pattern(
        preset: &str, size: usize, dark: [f64; 3], light: [f64; 3], seed: u64, name: Option<&str>,
    ) -> Result<Self> {
        if !matches!(preset, "cell" | "grid" | "panel" | "rivets" | "noise") {
            return Err(KeystoneError::invalid(format!("unknown texture pattern {preset:?}")));
        }
        if size == 0 { return Err(KeystoneError::invalid("pattern size must be positive")); }
        if size > MAX_PATTERN_SIZE {
            return Err(KeystoneError::invalid(format!("pattern size {size} is too large")));
        }
        let base = rgba(dark, "pattern dark")?;
        let accent = rgba(light, "pattern light")?;
        let pixels = match preset {
            "cell" => base.repeat(size * size),
            "grid" => pattern_grid(size, base, accent),
            "panel" => pattern_panel(size, base, accent),
            "rivets" => pattern_rivets(size, base, accent),
            "noise" => pattern_noise(size, base, accent, seed),
            _ => unreachable!(),
        };
        Self::new(size, size, pixels, name.unwrap_or_else(|| {
            // `format!` needs an owned string; the caller's name wins.
            "pattern"
        })).map(|mut texture| {
            if name.is_none() { texture.name = format!("pattern-{preset}"); }
            texture
        })
    }
}

fn pattern_grid(size: usize, base: [u8; 4], accent: [u8; 4]) -> Vec<u8> {
    let step = (size / 8).max(4);
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let color = if x % step == 0 || y % step == 0 { accent } else { base };
            pixels.extend_from_slice(&color);
        }
    }
    pixels
}

fn panel_color(edge: usize, inset: usize, outer: [u8; 4], inner: [u8; 4], base: [u8; 4]) -> [u8; 4] {
    if edge < inset { outer }
    else if edge < inset * 2 { inner }
    else { base }
}

fn pattern_panel(size: usize, base: [u8; 4], accent: [u8; 4]) -> Vec<u8> {
    let inset = (size / 16).max(1);
    let outer = blend(base, accent, 0.55);
    let inner = blend(base, accent, 0.25);
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let edge = x.min(size - 1 - x).min(y.min(size - 1 - y));
            pixels.extend_from_slice(&panel_color(edge, inset, outer, inner, base));
        }
    }
    pixels
}

fn pattern_rivets(size: usize, base: [u8; 4], accent: [u8; 4]) -> Vec<u8> {
    let mut pixels = pattern_panel(size, base, accent);
    let radius = (size / 16).max(1) as i64;
    let stud = blend(accent, base, 0.15);
    let limit = size as i64 - 1 - radius * 2;
    for (cx, cy) in [
        (radius * 2, radius * 2), (limit, radius * 2),
        (radius * 2, limit), (limit, limit),
    ] {
        for y in (cy - radius).max(0)..=(cy + radius).min(size as i64 - 1) {
            for x in (cx - radius).max(0)..=(cx + radius).min(size as i64 - 1) {
                let (dx, dy) = (x - cx, y - cy);
                if dx * dx + dy * dy <= radius * radius {
                    let offset = ((y as usize) * size + x as usize) * 4;
                    pixels[offset..offset + 4].copy_from_slice(&stud);
                }
            }
        }
    }
    pixels
}

/// Seeded speckle, using CPython's Mersenne Twister for exact parity.
fn pattern_noise(size: usize, base: [u8; 4], accent: [u8; 4], seed: u64) -> Vec<u8> {
    let mut rng = PyRandom::new(seed);
    let mut pixels = Vec::with_capacity(size * size * 4);
    for _ in 0..size * size {
        let amount = rng.random();
        pixels.extend_from_slice(&blend(base, accent, amount * amount));
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checker_is_deterministic_and_validated() {
        let dark = [0.1, 0.12, 0.16];
        let light = [0.18, 0.2, 0.25];
        let a = TextureData::checker(8, dark, light, 2, "checker").unwrap();
        let b = TextureData::checker(8, dark, light, 2, "checker").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.sha256().len(), 64);
        assert_eq!(a.rgba[0..4], [46, 51, 64, 255]);
        assert_eq!(a.rgba[8..12], [26, 31, 41, 255]);
        assert!(TextureData::new(2, 2, vec![0; 8], "bad").is_err());
        assert!(TextureData::checker(8, dark, light, 0, "x").is_err());
    }

    #[test]
    fn patterns_are_deterministic_within_rust() {
        let dark = [0.1, 0.12, 0.16];
        let light = [0.18, 0.2, 0.25];
        for preset in ["cell", "grid", "panel", "rivets", "noise"] {
            let a = TextureData::pattern(preset, 16, dark, light, 7, None).unwrap();
            let b = TextureData::pattern(preset, 16, dark, light, 7, None).unwrap();
            assert_eq!(a.sha256(), b.sha256());
            assert_eq!(a.name, format!("pattern-{preset}"));
        }
        assert!(TextureData::pattern("nope", 8, dark, light, 0, None).is_err());
    }
}
