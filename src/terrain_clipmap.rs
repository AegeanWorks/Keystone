//! Deterministic terrain clipmap settings, frames and camera-driven LOD.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Serializable clipmap geometry and height-field settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipmapSettings {
    pub tiles: u32,
    pub levels: u32,
    pub tile_size: u32,
    pub height_scale: f64,
    pub seed: u64,
}

impl ClipmapSettings {
    pub fn new(tiles: u32, levels: u32, tile_size: u32, height_scale: f64, seed: u64) -> Result<Self> {
        if tiles == 0 || levels == 0 || tile_size == 0 || !height_scale.is_finite()
            || height_scale < 0.0 {
            return Err(KeystoneError::invalid("clipmap needs positive geometry settings"));
        }
        Ok(Self { tiles, levels, tile_size, height_scale, seed })
    }

    pub fn to_json(&self) -> Value {
        json!({"tiles": self.tiles, "levels": self.levels, "tile_size": self.tile_size,
            "height_scale": self.height_scale, "seed": self.seed})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("tiles").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("levels").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("tile_size").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("height_scale").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
        )
    }

    pub fn report(&self) -> Value {
        json!({"tiles": self.tiles, "levels": self.levels, "tile_size": self.tile_size,
            "seed": self.seed})
    }
}

/// Deterministic analytic height field shared by CPU and GPU.
pub fn terrain_height(x: f64, z: f64, seed: u64) -> f64 {
    let phase = seed as f64 * 0.01;
    (x * 0.13 + phase).sin() * (z * 0.11).cos()
        + 0.5 * ((x + z) * 0.07 + phase).sin()
}

/// Stable identity of one clipmap tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TileKey {
    pub level: u32,
    pub x: u32,
    pub y: u32,
}

/// One resident terrain tile with a camera-selected level of detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipmapTile {
    pub key: TileKey,
    pub center: Vec3,
    pub lod: u32,
}

impl ClipmapTile {
    pub fn report(&self) -> Value {
        json!({"level": self.key.level, "x": self.key.x, "y": self.key.y,
            "center": self.center.as_array(), "lod": self.lod})
    }
}

/// Serializable per-frame clipmap state.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipmapFrame {
    pub camera: Vec3,
    pub tiles: Vec<ClipmapTile>,
}

impl ClipmapFrame {
    pub fn to_json(&self) -> Value {
        json!({"camera": self.camera.as_array(),
            "tiles": self.tiles.iter().map(|tile| tile.report()).collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let camera = value.get("camera").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("clipmap frame needs a camera"))?;
        if camera.len() != 3 { return Err(KeystoneError::invalid("clipmap camera needs three axes")); }
        let number = |index: usize| camera[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("clipmap camera must be numeric"));
        let mut frame = Self { camera: Vec3::new(number(0)?, number(1)?, number(2)?),
            tiles: Vec::new() };
        if let Some(tiles) = value.get("tiles").and_then(Value::as_array) {
            for entry in tiles {
                let key = TileKey {
                    level: entry.get("level").and_then(Value::as_u64).unwrap_or(0) as u32,
                    x: entry.get("x").and_then(Value::as_u64).unwrap_or(0) as u32,
                    y: entry.get("y").and_then(Value::as_u64).unwrap_or(0) as u32,
                };
                let center = entry.get("center").and_then(Value::as_array)
                    .ok_or_else(|| KeystoneError::invalid("clipmap tile needs a center"))?;
                if center.len() != 3 { return Err(KeystoneError::invalid("clipmap center needs three axes")); }
                let axis = |index: usize| center[index].as_f64()
                    .ok_or_else(|| KeystoneError::invalid("clipmap center must be numeric"));
                frame.tiles.push(ClipmapTile {
                    key,
                    center: Vec3::new(axis(0)?, axis(1)?, axis(2)?),
                    lod: entry.get("lod").and_then(Value::as_u64).unwrap_or(0) as u32,
                });
            }
        }
        Ok(frame)
    }

    pub fn report(&self) -> Value {
        json!({"camera": self.camera.as_array(), "tiles": self.tiles.len(),
            "lods": self.tiles.iter().map(|tile| tile.lod).collect::<Vec<_>>()})
    }
}

/// Deterministic camera-distance LOD selection, mirrored in the compute shader.
pub fn select_lod(settings: &ClipmapSettings, camera: Vec3, center: Vec3) -> u32 {
    let extent = settings.tile_size as f64 * settings.tiles as f64;
    let distance = (center - camera).length().max(0.0);
    let ratio = (distance / extent).max(1.0);
    (ratio.log2().floor().max(0.0) as u32).min(settings.levels - 1)
}

/// Build the full clipmap frame for one camera position.
pub fn build_frame(settings: &ClipmapSettings, camera: Vec3) -> Result<ClipmapFrame> {
    let mut tiles = Vec::with_capacity((settings.tiles * settings.tiles * settings.levels) as usize);
    for level in 0..settings.levels {
        let scale = 2u32.pow(level);
        for y in 0..settings.tiles {
            for x in 0..settings.tiles {
                let step = settings.tile_size * scale;
                let center = Vec3::new(
                    (x as i64 - settings.tiles as i64 / 2) as f64 * step as f64,
                    0.0,
                    (y as i64 - settings.tiles as i64 / 2) as f64 * step as f64,
                );
                let lod = select_lod(settings, camera, center);
                tiles.push(ClipmapTile { key: TileKey { level, x, y }, center, lod });
            }
        }
    }
    Ok(ClipmapFrame { camera, tiles })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_field_is_finite() {
        assert!(terrain_height(0.0, 0.0, 0).is_finite());
    }

    #[test]
    fn frame_has_all_levels() {
        let frame = build_frame(&ClipmapSettings::new(2, 3, 8, 1.0, 1).unwrap(), Vec3::ZERO).unwrap();
        assert_eq!(frame.tiles.len(), 12);
    }
}
