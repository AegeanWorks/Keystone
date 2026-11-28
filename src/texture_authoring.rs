//! Deterministic texture authoring: mip chains, shelf atlases, material slots
//! and RGBA PNG export. Pure data transforms; no image crate required.

use crate::error::{KeystoneError, Result};
use crate::texture::TextureData;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_MIP_LEVELS: usize = 16;

/// A complete level-0 image followed by successively halved box-filtered mips.
#[derive(Debug, Clone, PartialEq)]
pub struct MipChain {
    pub levels: Vec<TextureData>,
}

impl MipChain {
    pub fn report(&self) -> Value {
        json!({
            "levels": self.levels.iter().map(|level| json!({
                "width": level.width, "height": level.height,
                "sha256": level.sha256(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Build a deterministic mip chain with premultiplied-alpha 2x2 box filtering.
pub fn build_mips(texture: &TextureData, levels: usize) -> Result<MipChain> {
    if levels == 0 || levels > MAX_MIP_LEVELS {
        return Err(KeystoneError::invalid(format!(
            "mip levels must be between 1 and {MAX_MIP_LEVELS}")));
    }
    let mut built = vec![texture.clone()];
    while built.len() < levels {
        let previous = built.last().unwrap();
        if previous.width == 1 && previous.height == 1 { break; }
        let width = (previous.width / 2).max(1);
        let height = (previous.height / 2).max(1);
        let mut rgba = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let mut premultiplied = [0f64; 4];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let source_x = (x * 2 + dx).min(previous.width - 1);
                        let source_y = (y * 2 + dy).min(previous.height - 1);
                        let base = (source_y * previous.width + source_x) * 4;
                        let alpha = previous.rgba[base + 3] as f64 / 255.0;
                        for channel in 0..3 {
                            premultiplied[channel] += previous.rgba[base + channel] as f64 * alpha;
                        }
                        premultiplied[3] += previous.rgba[base + 3] as f64;
                    }
                }
                let alpha_average = premultiplied[3] / 4.0;
                let destination = (y * width + x) * 4;
                for channel in 0..3 {
                    let value = if alpha_average > 0.0 {
                        premultiplied[channel] / 4.0 * 255.0 / alpha_average
                    } else { 0.0 };
                    rgba[destination + channel] = value.round().clamp(0.0, 255.0) as u8;
                }
                rgba[destination + 3] = alpha_average.round().clamp(0.0, 255.0) as u8;
            }
        }
        let name = format!("{}@mip{}", texture.name, built.len());
        built.push(TextureData::new(width, height, rgba, name)?);
    }
    Ok(MipChain { levels: built })
}

/// One placed texture inside an atlas.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasRegion {
    pub name: String,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// Shelf-packed RGBA atlas with power-of-two dimensions.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureAtlas {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub regions: Vec<AtlasRegion>,
}

fn next_power_of_two(value: usize) -> usize {
    value.next_power_of_two().max(2)
}

impl TextureAtlas {
    /// Pack textures in ascending name order so byte output is reproducible.
    pub fn pack(textures: &[TextureData], padding: usize) -> Result<Self> {
        if textures.is_empty() { return Err(KeystoneError::invalid("atlas needs at least one texture")); }
        let mut sorted = textures.to_vec();
        sorted.sort_by(|a, b| a.name.cmp(&b.name));
        for texture in &sorted {
            if texture.name.trim().is_empty() { return Err(KeystoneError::invalid("atlas texture needs a name")); }
            if sorted.iter().filter(|other| other.name == texture.name).count() != 1 {
                return Err(KeystoneError::invalid("atlas texture names must be unique"));
            }
        }
        let area: usize = sorted.iter().map(|t| (t.width + padding) * (t.height + padding)).sum();
        let mut width = next_power_of_two((area as f64).sqrt().ceil() as usize);
        loop {
            let mut rgba = vec![0u8; width * width * 4];
            let mut regions = Vec::with_capacity(sorted.len());
            let (mut cursor_x, mut cursor_y, mut shelf_height) = (0usize, 0usize, 0usize);
            let mut overflow = false;
            for texture in &sorted {
                if cursor_x + texture.width > width {
                    cursor_x = 0;
                    cursor_y += shelf_height + padding;
                    shelf_height = 0;
                }
                if cursor_y + texture.height > width { overflow = true; break; }
                for y in 0..texture.height {
                    let source = y * texture.width * 4;
                    let destination = ((cursor_y + y) * width + cursor_x) * 4;
                    rgba[destination..destination + texture.width * 4]
                        .copy_from_slice(&texture.rgba[source..source + texture.width * 4]);
                }
                regions.push(AtlasRegion {
                    name: texture.name.clone(), x: cursor_x, y: cursor_y,
                    width: texture.width, height: texture.height,
                });
                cursor_x += texture.width + padding;
                shelf_height = shelf_height.max(texture.height);
            }
            if overflow { width *= 2; continue; }
            let height = next_power_of_two(cursor_y + shelf_height);
            rgba.resize(width * height * 4, 0);
            return Ok(Self { width, height, rgba, regions });
        }
    }

    pub fn region(&self, name: &str) -> Option<&AtlasRegion> {
        self.regions.iter().find(|region| region.name == name)
    }

    /// Normalized left, top, right, bottom coordinates for a region.
    pub fn uv(&self, name: &str) -> Option<[f64; 4]> {
        let region = self.region(name)?;
        Some([
            region.x as f64 / self.width as f64,
            region.y as f64 / self.height as f64,
            (region.x + region.width) as f64 / self.width as f64,
            (region.y + region.height) as f64 / self.height as f64,
        ])
    }

    pub fn texture(&self) -> TextureData {
        TextureData::new(self.width, self.height, self.rgba.clone(), "atlas").unwrap()
    }

    pub fn report(&self) -> Value {
        json!({
            "width": self.width, "height": self.height,
            "regions": self.regions.len(),
            "names": self.regions.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
            "sha256": self.texture().sha256(),
        })
    }
}

/// Validated mapping from material slot names to atlas texture names.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialSlots {
    pub slots: BTreeMap<String, String>,
}

impl MaterialSlots {
    pub const ALLOWED: &'static [&'static str] =
        &["albedo", "normal", "roughness", "metallic", "emissive", "ao"];

    pub fn new(entries: Vec<(String, String)>) -> Result<Self> {
        let mut slots = BTreeMap::new();
        for (slot, texture) in entries {
            if !Self::ALLOWED.contains(&slot.as_str()) {
                return Err(KeystoneError::invalid(format!("unknown material slot: {slot}")));
            }
            if texture.trim().is_empty() {
                return Err(KeystoneError::invalid("material slot texture name must be non-blank"));
            }
            if slots.insert(slot.clone(), texture).is_some() {
                return Err(KeystoneError::invalid(format!("duplicate material slot: {slot}")));
            }
        }
        Ok(Self { slots })
    }

    pub fn get(&self, slot: &str) -> Option<&str> {
        self.slots.get(slot).map(String::as_str)
    }

    pub fn validate(&self, atlas: &TextureAtlas) -> Result<()> {
        for texture in self.slots.values() {
            if atlas.region(texture).is_none() {
                return Err(KeystoneError::invalid(format!(
                    "material slot references missing atlas texture: {texture}")));
            }
        }
        Ok(())
    }

    pub fn report(&self) -> Value {
        json!({"slots": self.slots})
    }
}

/// Everything an offline content build emits for one texture set.
#[derive(Debug, Clone, PartialEq)]
pub struct AuthoredContent {
    pub atlas: TextureAtlas,
    pub mips: MipChain,
    pub png: Vec<u8>,
}

pub fn author(
    textures: &[TextureData], slots: &MaterialSlots, levels: usize, padding: usize,
) -> Result<AuthoredContent> {
    let atlas = TextureAtlas::pack(textures, padding)?;
    slots.validate(&atlas)?;
    let mips = build_mips(&atlas.texture(), levels)?;
    let png = encode_rgba_png(&atlas.texture())?;
    Ok(AuthoredContent { atlas, mips, png })
}

/// Free-function form of `TextureAtlas::pack` for pipeline callers.
pub fn pack_atlas(textures: &[TextureData], padding: usize) -> Result<TextureAtlas> {
    TextureAtlas::pack(textures, padding)
}

pub fn encode_rgba_png(texture: &TextureData) -> Result<Vec<u8>> {
    crate::png::encode_rgba8(texture.width as u32, texture.height as u32, &texture.rgba)
}

pub fn save_rgba_png(path: impl AsRef<Path>, texture: &TextureData) -> Result<()> {
    crate::png::save_rgba8(path, texture.width as u32, texture.height as u32, &texture.rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_names_are_a_fixed_vocabulary() {
        assert_eq!(MaterialSlots::ALLOWED.len(), 6);
        assert!(MaterialSlots::new(Vec::new()).unwrap().slots.is_empty());
    }

    #[test]
    fn uv_rectangles_are_normalized() {
        let texture = TextureData::new(2, 2, vec![255; 16], "tile").unwrap();
        let atlas = TextureAtlas::pack(&[texture], 0).unwrap();
        assert_eq!(atlas.uv("tile"), Some([0.0, 0.0, 1.0, 1.0]));
    }
}
