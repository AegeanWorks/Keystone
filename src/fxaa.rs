//! Pure, deterministic FXAA-style edge smoothing for RGB readback buffers.
//!
//! `PostPass::anti_alias` already accepts `"fxaa"` but no implementation ever
//! touched the pixels. This core owns the filtering decision; the caller owns
//! the render target and decides when to apply it.

use crate::error::{KeystoneError, Result};

/// Default minimum luma contrast that counts as an edge.
pub const DEFAULT_EDGE_THRESHOLD: f64 = 0.08;

fn luma(rgb: &[u8]) -> f64 {
    let (r, g, b) = (rgb[0] as f64 / 255.0, rgb[1] as f64 / 255.0, rgb[2] as f64 / 255.0);
    0.299 * r + 0.587 * g + 0.114 * b
}

/// Smooth contrast edges in a tightly packed 24-bit RGB buffer.
///
/// Flat regions are copied byte-for-byte. At an edge the pixel is blended
/// toward the neighbouring pixel along the higher-contrast axis, with a factor
/// proportional to how far the contrast exceeds the threshold. Border pixels
/// clamp their neighbours, so no out-of-bounds access occurs.
pub fn filter_rgb(pixels: &[u8], width: usize, height: usize, threshold: f64) -> Result<Vec<u8>> {
    if width == 0 || height == 0 {
        return Err(KeystoneError::invalid("FXAA dimensions must be positive"));
    }
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return Err(KeystoneError::invalid("FXAA threshold must be in [0, 1]"));
    }
    if pixels.len() != width * height * 3 {
        return Err(KeystoneError::invalid("FXAA input must be width*height*3 bytes"));
    }
    let mut out = pixels.to_vec();
    let index = |x: usize, y: usize| (y * width + x) * 3;
    let center = |x: usize, y: usize| luma(&pixels[index(x, y)..index(x, y) + 3]);

    for y in 0..height {
        for x in 0..width {
            let here = center(x, y);
            let west = center(x.saturating_sub(1), y);
            let east = center((x + 1).min(width - 1), y);
            let north = center(x, y.saturating_sub(1));
            let south = center(x, (y + 1).min(height - 1));
            let horizontal = (east - west).abs();
            let vertical = (south - north).abs();
            let (contrast, other) = if horizontal >= vertical {
                (horizontal, vertical)
            } else {
                (vertical, horizontal)
            };
            if contrast <= threshold { continue; }
            // Suppress diagonal-only specks: a second axis with comparable
            // contrast means this is a corner, not a clean edge.
            if other > contrast * 0.75 { continue; }
            let strength = ((contrast - threshold) / contrast) * 0.5;
            // Blend toward the neighbour that actually differs from this
            // pixel. Choosing the brighter neighbour would pick the clamped
            // self-pixel on the bright side of an edge and do nothing.
            let target_index = if horizontal >= vertical {
                let west_diff = (here - west).abs();
                let east_diff = (here - east).abs();
                if east_diff > west_diff {
                    index((x + 1).min(width - 1), y)
                } else {
                    index(x.saturating_sub(1), y)
                }
            } else {
                let north_diff = (here - north).abs();
                let south_diff = (here - south).abs();
                if south_diff > north_diff {
                    index(x, (y + 1).min(height - 1))
                } else {
                    index(x, y.saturating_sub(1))
                }
            };
            let at = index(x, y);
            for channel in 0..3 {
                let value = pixels[at + channel] as f64;
                let neighbour = pixels[target_index + channel] as f64;
                let blended = value * (1.0 - strength) + neighbour * strength;
                out[at + channel] = blended.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: usize, height: usize, value: u8) -> Vec<u8> {
        vec![value; width * height * 3]
    }

    #[test]
    fn flat_image_is_unchanged() {
        let pixels = solid(8, 8, 100);
        assert_eq!(filter_rgb(&pixels, 8, 8, DEFAULT_EDGE_THRESHOLD).unwrap(), pixels);
    }

    #[test]
    fn a_vertical_edge_is_softened() {
        // Two columns: left black, right white. The right-hand pixels of the
        // left column must brighten; the left-hand pixels of the right column
        // must darken.
        let mut pixels = Vec::new();
        for _ in 0..4 {
            pixels.extend_from_slice(&[0, 0, 0]);
            pixels.extend_from_slice(&[255, 255, 255]);
        }
        let out = filter_rgb(&pixels, 2, 4, DEFAULT_EDGE_THRESHOLD).unwrap();
        assert!(out[0] > pixels[0], "dark side should lift: {}", out[0]);
        assert!(out[3] < pixels[3], "bright side should drop: {}", out[3]);
        // The same column on a different row must receive the same blend.
        assert_eq!(out[3], out[9]);
    }

    #[test]
    fn border_pixels_are_handled_without_panicking() {
        let pixels = solid(1, 1, 7);
        assert_eq!(filter_rgb(&pixels, 1, 1, DEFAULT_EDGE_THRESHOLD).unwrap(), pixels);
        let pixels = solid(3, 3, 42);
        assert_eq!(filter_rgb(&pixels, 3, 3, DEFAULT_EDGE_THRESHOLD).unwrap(), pixels);
    }

    #[test]
    fn invalid_inputs_are_refused() {
        assert!(filter_rgb(&[], 0, 0, DEFAULT_EDGE_THRESHOLD).is_err());
        assert!(filter_rgb(&[0; 9], 2, 2, DEFAULT_EDGE_THRESHOLD).is_err());
        assert!(filter_rgb(&[0; 12], 2, 2, 1.5).is_err());
    }

    #[test]
    fn output_is_deterministic() {
        let pixels = solid(4, 4, 90);
        let first = filter_rgb(&pixels, 4, 4, DEFAULT_EDGE_THRESHOLD).unwrap();
        let second = filter_rgb(&pixels, 4, 4, DEFAULT_EDGE_THRESHOLD).unwrap();
        assert_eq!(first, second);
    }
}
