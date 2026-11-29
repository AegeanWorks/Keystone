//! Deterministic hierarchical-Z buffer and occlusion cull decisions.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Serializable occlusion cull configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct CullSettings {
    pub width: u32,
    pub height: u32,
    pub bias: f64,
}

impl CullSettings {
    pub fn new(width: u32, height: u32, bias: f64) -> Result<Self> {
        if width == 0 || height == 0 || !bias.is_finite() || bias < 0.0 {
            return Err(KeystoneError::invalid("cull settings need positive size and bias"));
        }
        Ok(Self { width, height, bias })
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "bias": self.bias})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("bias").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "bias": self.bias})
    }
}

/// One projected object bounds and its nearest depth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HiZObject {
    pub id: u64,
    pub rect: [f64; 4],
    pub depth: f64,
}

impl HiZObject {
    pub fn new(id: u64, rect: [f64; 4], depth: f64) -> Result<Self> {
        if rect[2] <= 0.0 || rect[3] <= 0.0 || rect.iter().any(|value| !value.is_finite())
            || !depth.is_finite() {
            return Err(KeystoneError::invalid("object needs a finite rect and depth"));
        }
        Ok(Self { id, rect, depth })
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "rect": self.rect, "depth": self.depth})
    }
}

/// Min-reduced hierarchical depth buffer with deterministic mip levels.
#[derive(Debug, Clone, PartialEq)]
pub struct HiZBuffer {
    pub width: usize,
    pub height: usize,
    pub levels: Vec<Vec<f32>>,
}

impl HiZBuffer {
    pub fn new(width: usize, height: usize, depth: &[f32]) -> Result<Self> {
        if width == 0 || height == 0 || depth.len() != width * height {
            return Err(KeystoneError::invalid("HiZ depth must match its dimensions"));
        }
        let mut levels = vec![depth.to_vec()];
        let (mut w, mut h) = (width, height);
        while w > 1 || h > 1 {
            let next_w = w.div_ceil(2);
            let next_h = h.div_ceil(2);
            let previous = levels.last().unwrap();
            let mut reduced = vec![1.0f32; next_w * next_h];
            for y in 0..next_h {
                for x in 0..next_w {
                    let mut minimum = 1.0f32;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let sx = (x * 2 + dx).min(w - 1);
                            let sy = (y * 2 + dy).min(h - 1);
                            minimum = minimum.min(previous[sy * w + sx]);
                        }
                    }
                    reduced[y * next_w + x] = minimum;
                }
            }
            levels.push(reduced);
            (w, h) = (next_w, next_h);
        }
        Ok(Self { width, height, levels })
    }

    pub fn mip_count(&self) -> usize { self.levels.len() }

    pub fn level_size(&self, level: usize) -> (usize, usize) {
        let scale = 1usize << level.min(self.levels.len() - 1);
        (self.width.div_ceil(scale).max(1), self.height.div_ceil(scale).max(1))
    }

    pub fn sample(&self, level: usize, x: usize, y: usize) -> f32 {
        let level = level.min(self.levels.len() - 1);
        let (w, h) = self.level_size(level);
        self.levels[level][y.min(h - 1) * w + x.min(w - 1)]
    }

    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "levels": self.levels})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let width = value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize;
        let height = value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize;
        let levels = value.get("levels").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("HiZ needs depth levels"))?
            .iter().map(|level| level.as_array()
                .ok_or_else(|| KeystoneError::invalid("HiZ level must be an array"))
                .and_then(|entries| entries.iter().map(|entry| entry.as_f64()
                    .map(|value| value as f32)
                    .ok_or_else(|| KeystoneError::invalid("HiZ depth must be numeric")))
                    .collect::<Result<Vec<_>>>()))
            .collect::<Result<Vec<_>>>()?;
        let buffer = Self::new(width, height, levels.first()
            .ok_or_else(|| KeystoneError::invalid("HiZ needs a base level"))?)?;
        if buffer.levels == levels { Ok(buffer) } else {
            Err(KeystoneError::invalid("HiZ levels are inconsistent"))
        }
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "mips": self.mip_count(),
            "texels": self.levels.iter().map(|level| level.len()).sum::<usize>()})
    }
}

/// Deterministic visibility decisions from an HiZ buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CullResult {
    pub visible: Vec<u64>,
    pub hidden: Vec<u64>,
}

impl CullResult {
    pub fn report(&self) -> Value {
        json!({"visible": self.visible.len(), "hidden": self.hidden.len()})
    }

    pub fn to_json(&self) -> Value {
        json!({"visible": self.visible, "hidden": self.hidden})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read = |key: &str| -> Result<Vec<u64>> {
            value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("cull result needs id arrays"))?
                .iter().map(|entry| entry.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("cull id must be numeric")))
                .collect()
        };
        Ok(Self { visible: read("visible")?, hidden: read("hidden")? })
    }
}

/// Serializable culler state; decisions are pure over objects and HiZ levels.
#[derive(Debug, Clone, PartialEq)]
pub struct HizCuller {
    pub settings: CullSettings,
}

impl HizCuller {
    pub fn new(settings: CullSettings) -> Self { Self { settings } }

    pub fn cull(&self, objects: &[HiZObject], hiz: &HiZBuffer) -> Result<CullResult> {
        let mut visible = Vec::new();
        let mut hidden = Vec::new();
        let mut used = BTreeSet::new();
        for object in objects {
            if !used.insert(object.id) {
                return Err(KeystoneError::invalid("duplicate object id"));
            }
            let size = object.rect[2].max(object.rect[3]);
            let level = (size.log2().floor().max(0.0) as usize)
                .min(hiz.mip_count() - 1);
            let (level_width, level_height) = hiz.level_size(level);
            let samples = [
                (object.rect[0], object.rect[1]),
                (object.rect[0] + object.rect[2], object.rect[1]),
                (object.rect[0], object.rect[1] + object.rect[3]),
                (object.rect[0] + object.rect[2], object.rect[1] + object.rect[3]),
                (object.rect[0] + object.rect[2] * 0.5,
                    object.rect[1] + object.rect[3] * 0.5),
            ];
            let mut minimum = 1.0f32;
            for (x, y) in samples {
                let sx = ((x / self.settings.width as f64 * level_width as f64) as usize)
                    .min(level_width - 1);
                let sy = ((y / self.settings.height as f64 * level_height as f64) as usize)
                    .min(level_height - 1);
                minimum = minimum.min(hiz.sample(level, sx, sy));
            }
            if minimum as f64 + self.settings.bias < object.depth {
                hidden.push(object.id);
            } else {
                visible.push(object.id);
            }
        }
        Ok(CullResult { visible, hidden })
    }

    pub fn report(&self) -> Value { self.settings.report() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hierarchy_shrinks_to_one_texel() {
        let hiz = HiZBuffer::new(4, 4, &vec![0.5; 16]).unwrap();
        assert_eq!(hiz.level_size(hiz.mip_count() - 1), (1, 1));
        assert_eq!(hiz.sample(hiz.mip_count() - 1, 0, 0), 0.5);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let hiz = HiZBuffer::new(2, 2, &vec![1.0; 4]).unwrap();
        let culler = HizCuller::new(CullSettings::new(2, 2, 0.0).unwrap());
        let object = HiZObject::new(1, [0.0, 0.0, 1.0, 1.0], 0.5).unwrap();
        assert!(culler.cull(&[object, object], &hiz).is_err());
    }
}
