//! Deterministic shelf-packed texture atlas layouts.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// One placed atlas rectangle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasRect {
    pub id: String,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl AtlasRect {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "x": self.x, "y": self.y,
            "width": self.width, "height": self.height})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read = |key: &str| value.get(key).and_then(Value::as_u64)
            .map(|number| number as usize)
            .ok_or_else(|| KeystoneError::invalid("atlas rect field is missing"));
        Ok(Self {
            id: value.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            x: read("x")?, y: read("y")?, width: read("width")?, height: read("height")?,
        })
    }
}

/// Serializable atlas layout snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasLayout {
    pub width: usize,
    pub height: usize,
    pub padding: usize,
    pub rects: Vec<AtlasRect>,
}

impl AtlasLayout {
    pub fn to_json(&self) -> Value {
        json!({"width": self.width, "height": self.height, "padding": self.padding,
            "rects": self.rects.iter().map(|rect| rect.to_json()).collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let rects = value.get("rects").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("atlas rects must be an array"))?
            .iter().map(AtlasRect::from_json).collect::<Result<Vec<_>>>()?;
        Ok(Self {
            width: value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            height: value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            padding: value.get("padding").and_then(Value::as_u64).unwrap_or(0) as usize,
            rects,
        })
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height,
            "padding": self.padding, "entries": self.rects.len()})
    }
}

/// Deterministic shelf packer with stable insertion order.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasPacker {
    layout: AtlasLayout,
    shelf_x: usize,
    shelf_y: usize,
    shelf_height: usize,
}

impl AtlasPacker {
    pub fn new(width: usize, height: usize, padding: usize) -> Result<Self> {
        if width == 0 || height == 0 || padding > width.min(height) {
            return Err(KeystoneError::invalid("atlas dimensions and padding are invalid"));
        }
        Ok(Self {
            layout: AtlasLayout { width, height, padding, rects: Vec::new() },
            shelf_x: 0, shelf_y: 0, shelf_height: 0,
        })
    }

    pub fn layout(&self) -> &AtlasLayout { &self.layout }

    pub fn insert(&mut self, id: &str, width: usize, height: usize) -> Result<AtlasRect> {
        if id.trim().is_empty() || width == 0 || height == 0 {
            return Err(KeystoneError::invalid("atlas entry needs an id and positive size"));
        }
        if self.layout.rects.iter().any(|rect| rect.id == id) {
            return Err(KeystoneError::invalid("atlas id already exists"));
        }
        if width > self.layout.width || height > self.layout.height {
            return Err(KeystoneError::invalid("atlas entry exceeds atlas dimensions"));
        }
        if self.shelf_x + width + self.layout.padding > self.layout.width {
            self.shelf_x = 0;
            self.shelf_y += self.shelf_height + self.layout.padding;
            self.shelf_height = 0;
        }
        if self.shelf_y + height > self.layout.height {
            return Err(KeystoneError::invalid("atlas is full"));
        }
        let rect = AtlasRect { id: id.to_string(), x: self.shelf_x, y: self.shelf_y,
            width, height };
        self.shelf_x += width + self.layout.padding;
        self.shelf_height = self.shelf_height.max(height);
        self.layout.rects.push(rect.clone());
        Ok(rect)
    }

    pub fn report(&self) -> Value { self.layout.report() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packer_rejects_duplicate_ids() {
        let mut packer = AtlasPacker::new(32, 32, 1).unwrap();
        packer.insert("a", 4, 4).unwrap();
        assert!(packer.insert("a", 4, 4).is_err());
    }

    #[test]
    fn layout_reports_entries() {
        let mut packer = AtlasPacker::new(32, 32, 1).unwrap();
        packer.insert("a", 4, 4).unwrap();
        assert_eq!(packer.report()["entries"], 1);
    }
}
