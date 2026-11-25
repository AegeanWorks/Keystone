//! Frame statistics and stable report schema (port of `keystone.analysis`).

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::replay::stable_hash;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const GRID: usize = 8;

/// The machine-readable report schema shared with AI clients.
pub fn report_schema() -> Value {
    json!({
        "version": 11,
        "fields": {
            "image": ["path", "width", "height", "rgba_sha256", "png_sha256"],
            "stats": ["mean_rgb", "mean_luma", "content_pixels", "content_ratio", "content_bbox", "dominant_colors", "grid_luma"],
            "scene": ["camera", "node_count", "nodes", "shadows", "color", "post", "bloom", "sprites", "culling"],
            "shadows": ["enabled", "size"],
            "color": ["enabled"], "post": ["enabled"], "bloom": ["enabled"],
            "sprites": ["enabled"], "culling": ["enabled"],
            "fx": ["alive", "drawn", "enabled"],
            "node": ["id", "name", "parent", "parent_id", "visible", "tags", "layer", "components", "world", "screen", "bbox", "triangles", "material", "sprite"],
            "sprite": ["size", "color", "alpha"],
            "material": ["color", "specular", "shininess", "checker_scale", "metallic", "roughness", "emissive", "opacity", "texture"],
            "texture": ["name", "width", "height", "sha256"],
            "ui": ["visible", "paused", "labels", "buttons"],
            "ui_label": ["text", "x", "y", "scale", "color"],
            "ui_button": ["label", "action", "rect", "selected", "hovered"],
        },
    })
}

/// Compute luma/content/dominant-color/grid statistics for an RGBA8 frame.
pub fn frame_stats(
    pixels: &[u8], width: usize, height: usize, background: Vec3, flip: bool,
) -> Result<Value> {
    let expected = width.saturating_mul(height).saturating_mul(4);
    if pixels.len() != expected {
        return Err(KeystoneError::invalid(format!("expected {expected} RGBA bytes, got {}", pixels.len())));
    }
    let mut rows: Vec<&[u8]> = (0..height)
        .map(|row| &pixels[row * width * 4..(row + 1) * width * 4]).collect();
    if flip { rows.reverse(); }
    let bg = (background.x * 255.0, background.y * 255.0, background.z * 255.0);
    let (mut total_r, mut total_g, mut total_b, mut total_luma) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut content = 0usize;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, -1isize, -1isize);
    let mut bins: BTreeMap<(u8, u8, u8), usize> = BTreeMap::new();
    let mut grid = vec![vec![0.0f64; GRID]; GRID];
    let mut counts = vec![vec![0usize; GRID]; GRID];
    for (y, row) in rows.iter().enumerate() {
        for x in 0..width {
            let offset = x * 4;
            let (red, green, blue) = (row[offset], row[offset + 1], row[offset + 2]);
            let luma = 0.2126 * red as f64 + 0.7152 * green as f64 + 0.0722 * blue as f64;
            total_r += red as f64;
            total_g += green as f64;
            total_b += blue as f64;
            total_luma += luma;
            let distance = (red as f64 - bg.0).powi(2)
                + (green as f64 - bg.1).powi(2) + (blue as f64 - bg.2).powi(2);
            if distance > 144.0 {
                content += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x as isize);
                max_y = max_y.max(y as isize);
            }
            let key = (red >> 4, green >> 4, blue >> 4);
            *bins.entry(key).or_default() += 1;
            let gy = y * GRID / height;
            let gx = x * GRID / width;
            grid[gy][gx] += luma;
            counts[gy][gx] += 1;
        }
    }
    let count = (width * height).max(1) as f64;
    for gy in 0..GRID {
        for gx in 0..GRID {
            grid[gy][gx] = (grid[gy][gx] / counts[gy][gx].max(1) as f64 * 100.0).round() / 100.0;
        }
    }
    let mut dominant_entries: Vec<((u8, u8, u8), usize)> = bins.into_iter().collect();
    dominant_entries.sort_by(|a, b| b.1.cmp(&a.1));
    let dominant: Vec<Value> = dominant_entries.into_iter().take(5).map(|(key, pixels)| {
        json!({"rgb": [key.0 * 16 + 8, key.1 * 16 + 8, key.2 * 16 + 8], "pixels": pixels})
    }).collect();
    let round2 = |value: f64| (value * 100.0).round() / 100.0;
    let bbox = if max_x >= 0 {
        json!([min_x, min_y, max_x, max_y])
    } else { Value::Null };
    Ok(json!({
        "mean_rgb": [round2(total_r / count), round2(total_g / count), round2(total_b / count)],
        "mean_luma": round2(total_luma / count),
        "content_pixels": content,
        "content_ratio": (content as f64 / count * 10000.0).round() / 10000.0,
        "content_bbox": bbox,
        "dominant_colors": dominant,
        "grid_luma": grid,
    }))
}

/// A stable hash over an analysis report's core fields.
pub fn report_hash(report: &Value) -> Result<String> {
    let obj = report.as_object().ok_or_else(|| KeystoneError::invalid("report must be a mapping"))?;
    stable_hash(&json!({
        "image": obj.get("image").cloned().unwrap_or(Value::Null),
        "stats": obj.get("stats").cloned().unwrap_or(Value::Null),
        "nodes": obj.get("scene").and_then(|s| s.get("nodes")).cloned().unwrap_or(Value::Null),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_matches_python() {
        let schema = report_schema();
        assert_eq!(schema["version"], 11);
        assert_eq!(schema["fields"]["stats"][1], "mean_luma");
        assert_eq!(schema["fields"]["node"][0], "id");
    }

    #[test]
    fn frame_stats_detects_content() {
        let mut pixels = vec![0u8; 4 * 4 * 4];
        for pixel in pixels.chunks_exact_mut(4) { pixel.copy_from_slice(&[200, 200, 200, 255]); }
        pixels[0..4].copy_from_slice(&[255, 0, 0, 255]);
        let background = Vec3::new(200.0 / 255.0, 200.0 / 255.0, 200.0 / 255.0);
        let stats = frame_stats(&pixels, 4, 4, background, true).unwrap();
        assert_eq!(stats["content_pixels"], 1);
        assert_eq!(stats["content_bbox"], json!([0, 3, 0, 3]));
        assert_eq!(stats["grid_luma"].as_array().unwrap().len(), GRID);
        assert!(stats["mean_luma"].as_f64().unwrap() > 0.0);
        assert!(frame_stats(&[0; 4], 4, 4, Vec3::ZERO, true).is_err());
        assert_eq!(report_hash(&json!({"stats": {"mean_luma": 1.0}})).unwrap().len(), 32);
    }
}
