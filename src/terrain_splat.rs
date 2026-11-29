//! Deterministic terrain material splatting with serialized layer documents.

use crate::editor_widgets::{asset_cards, AssetCard};
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::terrain_clipmap::terrain_height;
use serde_json::{json, Value};

/// One terrain material layer with height/slope affinities.
#[derive(Debug, Clone, PartialEq)]
pub struct SplatLayer {
    pub id: String,
    pub name: String,
    pub color: Vec3,
    pub roughness: f64,
    pub metallic: f64,
    pub height_bias: f64,
    pub slope_bias: f64,
}

impl SplatLayer {
    pub fn new(
        id: &str, name: &str, color: Vec3, roughness: f64, metallic: f64,
        height_bias: f64, slope_bias: f64,
    ) -> Result<Self> {
        if id.trim().is_empty() || name.trim().is_empty() {
            return Err(KeystoneError::invalid("splat layer needs an id and name"));
        }
        color.require_finite("splat color")?;
        for value in [roughness, metallic, height_bias, slope_bias] {
            if !value.is_finite() { return Err(KeystoneError::invalid("splat tuning must be finite")); }
        }
        Ok(Self { id: id.to_string(), name: name.to_string(), color, roughness,
            metallic, height_bias, slope_bias })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "color": self.color.as_array(),
            "roughness": self.roughness, "metallic": self.metallic,
            "height_bias": self.height_bias, "slope_bias": self.slope_bias})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let color = value.get("color").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("splat layer needs a color"))?;
        if color.len() != 3 { return Err(KeystoneError::invalid("splat color needs three channels")); }
        let number = |index: usize| color[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("splat color must be numeric"));
        Self::new(
            value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("splat layer needs an id"))?,
            value.get("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("splat layer needs a name"))?,
            Vec3::new(number(0)?, number(1)?, number(2)?),
            value.get("roughness").and_then(Value::as_f64).unwrap_or(0.8),
            value.get("metallic").and_then(Value::as_f64).unwrap_or(0.0),
            value.get("height_bias").and_then(Value::as_f64).unwrap_or(0.0),
            value.get("slope_bias").and_then(Value::as_f64).unwrap_or(0.0),
        )
    }
}

/// Serializable splat layer document.
#[derive(Debug, Clone, PartialEq)]
pub struct SplatDocument {
    pub name: String,
    pub resolution: usize,
    pub layers: Vec<SplatLayer>,
}

impl SplatDocument {
    pub fn new(name: &str, resolution: usize, layers: Vec<SplatLayer>) -> Result<Self> {
        if name.trim().is_empty() || resolution == 0 || layers.is_empty() || layers.len() > 4 {
            return Err(KeystoneError::invalid("splat document needs a name, resolution and layers"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for layer in &layers {
            if !ids.insert(layer.id.as_str()) {
                return Err(KeystoneError::invalid("splat layer ids must be unique"));
            }
        }
        Ok(Self { name: name.to_string(), resolution, layers })
    }

    pub fn to_json(&self) -> Value {
        json!({"name": self.name, "resolution": self.resolution,
            "layers": self.layers.iter().map(|layer| layer.to_json()).collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let layers = value.get("layers").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("splat layers must be an array"))?
            .iter().map(SplatLayer::from_json).collect::<Result<Vec<_>>>()?;
        Self::new(
            value.get("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("splat document needs a name"))?,
            value.get("resolution").and_then(Value::as_u64).unwrap_or(0) as usize,
            layers,
        )
    }

    pub fn report(&self) -> Value {
        json!({"name": self.name, "resolution": self.resolution,
            "layers": self.layers.len()})
    }
}

/// Blended material sample produced by the splat mask.
#[derive(Debug, Clone, PartialEq)]
pub struct SplatSample {
    pub color: Vec3,
    pub roughness: f64,
    pub metallic: f64,
}

/// Fixed-step splat mask evaluator whose state can be serialized and replayed.
#[derive(Debug, Clone, PartialEq)]
pub struct SplatRuntime {
    document: SplatDocument,
    mask: Vec<[f32; 4]>,
    tick: u64,
}

impl SplatRuntime {
    pub fn new(document: SplatDocument) -> Result<Self> {
        let texels = document.resolution * document.resolution;
        Ok(Self { document, mask: vec![[0.0; 4]; texels], tick: 0 })
    }

    pub fn document(&self) -> &SplatDocument { &self.document }
    pub fn mask(&self) -> &[[f32; 4]] { &self.mask }

    fn weights(&self, u: f64, v: f64) -> Vec<f64> {
        let height = terrain_height(u * 8.0, v * 8.0, 1);
        let slope = (terrain_height(u * 8.0 + 0.1, v * 8.0, 1) - height).abs()
            + (terrain_height(u * 8.0, v * 8.0 + 0.1, 1) - height).abs();
        let mut weights = Vec::with_capacity(self.document.layers.len());
        for layer in &self.document.layers {
            let h = height - layer.height_bias;
            let s = slope - layer.slope_bias;
            weights.push((-(h * h + s * s) / 0.5).exp());
        }
        let total: f64 = weights.iter().sum();
        if total > 0.0 { weights.iter_mut().for_each(|weight| *weight /= total); }
        weights
    }

    /// Evaluate all mask texels deterministically for one fixed step.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("splat step must be positive and finite"));
        }
        let resolution = self.document.resolution;
        for y in 0..resolution {
            for x in 0..resolution {
                let weights = self.weights(
                    x as f64 / resolution as f64, y as f64 / resolution as f64);
                let mut texel = [0.0f32; 4];
                for (slot, weight) in weights.iter().take(4).enumerate() {
                    texel[slot] = *weight as f32;
                }
                self.mask[y * resolution + x] = texel;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn sample(&self, u: f64, v: f64) -> SplatSample {
        let resolution = self.document.resolution;
        let x = ((u.clamp(0.0, 1.0) * resolution as f64) as usize).min(resolution - 1);
        let y = ((v.clamp(0.0, 1.0) * resolution as f64) as usize).min(resolution - 1);
        let weights = self.mask[y * resolution + x];
        let total: f64 = weights.iter().map(|weight| *weight as f64).sum();
        let mut color = Vec3::ZERO;
        let mut roughness = 0.0;
        let mut metallic = 0.0;
        for (index, weight) in weights.iter().enumerate() {
            let fraction = if total > 0.0 { *weight as f64 / total } else { 0.0 };
            if let Some(layer) = self.document.layers.get(index) {
                color = color + layer.color * fraction;
                roughness += layer.roughness * fraction;
                metallic += layer.metallic * fraction;
            }
        }
        SplatSample { color, roughness, metallic }
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "document": self.document.to_json(),
            "mask": self.mask, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let document = SplatDocument::from_json(
            value.get("document").ok_or_else(|| KeystoneError::invalid("splat document required"))?)?;
        let mut runtime = Self::new(document)?;
        if let Some(mask) = value.get("mask").and_then(Value::as_array) {
            for (index, entry) in mask.iter().enumerate() {
                let texel = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("splat mask texel must be an array"))?;
                if texel.len() != 4 || index >= runtime.mask.len() {
                    return Err(KeystoneError::invalid("splat mask has the wrong shape"));
                }
                for channel in 0..4 {
                    runtime.mask[index][channel] = texel[channel].as_f64()
                        .ok_or_else(|| KeystoneError::invalid("splat mask must be numeric"))? as f32;
                }
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "layers": self.document.layers.len(),
            "resolution": self.document.resolution, "texels": self.mask.len()})
    }
}

/// Reversible editor over splat layer documents.
#[derive(Debug, Clone, PartialEq)]
pub struct SplatEditor {
    document: SplatDocument,
    history: Vec<SplatDocument>,
    redo: Vec<SplatDocument>,
}

impl SplatEditor {
    pub fn new(document: SplatDocument) -> Result<Self> {
        Ok(Self { document, history: Vec::new(), redo: Vec::new() })
    }

    pub fn document(&self) -> &SplatDocument { &self.document }

    fn record(&mut self) {
        self.history.push(self.document.clone());
        self.redo.clear();
    }

    pub fn add_layer(&mut self, layer: SplatLayer) -> Result<()> {
        if self.document.layers.len() >= 4 {
            return Err(KeystoneError::invalid("splat document supports four layers"));
        }
        self.record();
        self.document.layers.push(layer);
        Ok(())
    }

    pub fn remove_layer(&mut self, id: &str) -> Result<()> {
        self.record();
        let before = self.document.layers.len();
        self.document.layers.retain(|layer| layer.id != id);
        if self.document.layers.len() == before {
            self.history.pop();
            return Err(KeystoneError::invalid("splat layer does not exist"));
        }
        if self.document.layers.is_empty() {
            self.history.pop();
            return Err(KeystoneError::invalid("splat document needs a layer"));
        }
        Ok(())
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.history.pop().ok_or_else(|| KeystoneError::invalid("no splat undo"))?;
        self.redo.push(self.document.clone());
        self.document = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("no splat redo"))?;
        self.history.push(self.document.clone());
        self.document = next;
        Ok(())
    }

    pub fn refresh_browser(&self, width: usize, height: usize) -> Result<Vec<AssetCard>> {
        let entries = self.document.layers.iter()
            .map(|layer| (layer.id.clone(), "splat-layer".to_string()))
            .collect::<Vec<_>>();
        asset_cards(&entries, width, height)
    }

    pub fn report(&self) -> Value {
        json!({"layers": self.document.layers.len(),
            "undo_depth": self.history.len(), "redo_depth": self.redo.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = SplatRuntime::new(SplatDocument::new(
            "a", 2, vec![SplatLayer::new("a", "A", Vec3::ONE, 0.5, 0.0, 0.0, 0.0).unwrap()]
        ).unwrap()).unwrap();
        assert!(runtime.step(0.0).is_err());
    }

    #[test]
    fn editor_reports_layer_count() {
        let editor = SplatEditor::new(SplatDocument::new(
            "a", 2, vec![SplatLayer::new("a", "A", Vec3::ONE, 0.5, 0.0, 0.0, 0.0).unwrap()]
        ).unwrap()).unwrap();
        assert_eq!(editor.report()["layers"], 1);
    }
}
