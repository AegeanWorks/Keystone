//! Deterministic virtual-texture feedback, page tables and CPU sampling.

use crate::error::{KeystoneError, Result};
use crate::texture::TextureData;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Stable identity of one virtual page at one mip level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageKey {
    pub mip: u32,
    pub x: u32,
    pub y: u32,
}

impl PageKey {
    pub fn report(&self) -> Value {
        json!({"mip": self.mip, "x": self.x, "y": self.y})
    }
}

/// A bounded virtual texture description; no pixels are owned here.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualTexture {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub page_size: u32,
    pub mips: u32,
    pub capacity: usize,
}

impl VirtualTexture {
    pub fn new(
        id: &str, width: u32, height: u32, page_size: u32, mips: u32, capacity: usize,
    ) -> Result<Self> {
        if id.trim().is_empty() || width == 0 || height == 0 || page_size == 0
            || mips == 0 || capacity == 0 {
            return Err(KeystoneError::invalid("virtual texture needs positive dimensions"));
        }
        Ok(Self { id: id.to_string(), width, height, page_size, mips, capacity })
    }

    pub fn mip_dimensions(&self, mip: u32) -> (u32, u32) {
        let shift = mip.min(self.mips - 1);
        ((self.width >> shift).max(1), (self.height >> shift).max(1))
    }

    pub fn pages_per_axis(&self, mip: u32) -> (u32, u32) {
        let (width, height) = self.mip_dimensions(mip);
        (width.div_ceil(self.page_size), height.div_ceil(self.page_size))
    }

    /// Convert screen-space samples and derivatives into unique page requests.
    pub fn feedback(&self, samples: &[(f64, f64, f64, f64)]) -> Vec<PageKey> {
        let mut found = BTreeSet::new();
        for (u, v, du, dv) in samples {
            let footprint = du.abs().max(dv.abs()) * self.width as f64;
            let mip = if footprint > 1.0 {
                (footprint.log2().floor() as u32).min(self.mips - 1)
            } else {
                0
            };
            let (pages_x, pages_y) = self.pages_per_axis(mip);
            let x = ((u.clamp(0.0, 1.0) * pages_x as f64) as u32).min(pages_x - 1);
            let y = ((v.clamp(0.0, 1.0) * pages_y as f64) as u32).min(pages_y - 1);
            found.insert(PageKey { mip, x, y });
        }
        found.into_iter().collect()
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "width": self.width, "height": self.height,
            "page_size": self.page_size, "mips": self.mips, "capacity": self.capacity})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let get = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("virtual texture field is missing"));
        Self::new(
            value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("virtual texture needs an id"))?,
            get("width")? as u32, get("height")? as u32, get("page_size")? as u32,
            get("mips")? as u32, get("capacity")? as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "pages_x": self.pages_per_axis(0).0,
            "pages_y": self.pages_per_axis(0).1, "capacity": self.capacity})
    }
}

#[derive(Debug, Clone, PartialEq)]
struct PageEntry {
    slot: u32,
    last_used: u64,
}

/// Admission and eviction decisions from one feedback update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageUpdate {
    pub admitted: Vec<PageKey>,
    pub evicted: Vec<PageKey>,
    pub resident: usize,
}

impl PageUpdate {
    pub fn report(&self) -> Value {
        json!({"admitted": self.admitted.iter().map(|key| key.report()).collect::<Vec<_>>(),
            "evicted": self.evicted.iter().map(|key| key.report()).collect::<Vec<_>>(),
            "resident": self.resident})
    }
}

/// Deterministic bounded page cache with stable least-recently-used eviction.
#[derive(Debug, Clone, PartialEq)]
pub struct PageCache {
    capacity: usize,
    entries: BTreeMap<PageKey, PageEntry>,
    free_slots: Vec<u32>,
    next_slot: u32,
    tick: u64,
}

impl PageCache {
    pub fn new(capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(KeystoneError::invalid("page cache capacity must be positive"));
        }
        Ok(Self { capacity, entries: BTreeMap::new(), free_slots: Vec::new(),
            next_slot: 0, tick: 0 })
    }

    pub fn slot(&self, key: &PageKey) -> Option<u32> {
        self.entries.get(key).map(|entry| entry.slot)
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn capacity(&self) -> usize { self.capacity }

    /// Admit requested pages, evicting the oldest entry when at capacity.
    pub fn update(&mut self, _texture: &VirtualTexture, requests: &[PageKey]) -> Result<PageUpdate> {
        let mut admitted = Vec::new();
        let mut evicted = Vec::new();
        for key in requests.iter().copied().collect::<BTreeSet<_>>() {
            self.tick += 1;
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.last_used = self.tick;
                continue;
            }
            if self.entries.len() >= self.capacity {
                let oldest = self.entries.iter()
                    .min_by_key(|(page, entry)| (entry.last_used, **page))
                    .map(|(page, entry)| (*page, entry.slot));
                if let Some((page, slot)) = oldest {
                    self.entries.remove(&page);
                    self.free_slots.push(slot);
                    evicted.push(page);
                }
            }
            let slot = self.free_slots.pop().unwrap_or_else(|| {
                let slot = self.next_slot;
                self.next_slot += 1;
                slot
            });
            self.entries.insert(key, PageEntry { slot, last_used: self.tick });
            admitted.push(key);
        }
        Ok(PageUpdate { admitted, evicted, resident: self.entries.len() })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "capacity": self.capacity, "next_slot": self.next_slot,
            "free_slots": self.free_slots, "tick": self.tick,
            "entries": self.entries.iter().map(|(key, entry)| json!({
                "key": key.report(), "slot": entry.slot, "last_used": entry.last_used,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let capacity = value.get("capacity").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("page cache needs a capacity"))? as usize;
        let mut cache = Self::new(capacity)?;
        cache.next_slot = value.get("next_slot").and_then(Value::as_u64).unwrap_or(0) as u32;
        cache.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        cache.free_slots = value.get("free_slots").and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(|entry| entry.as_u64())
                .map(|slot| slot as u32).collect()).unwrap_or_default();
        if let Some(entries) = value.get("entries").and_then(Value::as_array) {
            for entry in entries {
                let key = entry.get("key").ok_or_else(|| KeystoneError::invalid("page key missing"))?;
                let page = PageKey {
                    mip: key.get("mip").and_then(Value::as_u64).unwrap_or(0) as u32,
                    x: key.get("x").and_then(Value::as_u64).unwrap_or(0) as u32,
                    y: key.get("y").and_then(Value::as_u64).unwrap_or(0) as u32,
                };
                cache.entries.insert(page, PageEntry {
                    slot: entry.get("slot").and_then(Value::as_u64).unwrap_or(0) as u32,
                    last_used: entry.get("last_used").and_then(Value::as_u64).unwrap_or(0),
                });
            }
        }
        Ok(cache)
    }

    pub fn report(&self) -> Value {
        json!({"capacity": self.capacity, "resident": self.entries.len(),
            "tick": self.tick, "slots": self.entries.values()
                .map(|entry| entry.slot).collect::<Vec<_>>()})
    }
}

/// Physical atlas layout derived from a page cache and a source texture.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualTextureAtlas {
    pub texture: TextureData,
    pub slots_x: u32,
    pub slots_y: u32,
    pub page_size: u32,
}

impl VirtualTextureAtlas {
    pub fn build(
        texture: &VirtualTexture, cache: &PageCache, source: &TextureData,
    ) -> Result<Self> {
        let slots_x = (cache.capacity() as f64).sqrt().ceil().max(1.0) as u32;
        let slots_y = cache.capacity().div_ceil(slots_x as usize).max(1) as u32;
        let width = slots_x * texture.page_size;
        let height = slots_y * texture.page_size;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for (key, entry) in &cache.entries {
            let slot_x = entry.slot % slots_x;
            let slot_y = entry.slot / slots_x;
            let scale = 1u32 << key.mip.min(texture.mips - 1);
            for py in 0..texture.page_size {
                for px in 0..texture.page_size {
                    let source_x = ((key.x * texture.page_size + px) * scale)
                        .min(source.width.saturating_sub(1) as u32) as usize;
                    let source_y = ((key.y * texture.page_size + py) * scale)
                        .min(source.height.saturating_sub(1) as u32) as usize;
                    let from = (source_y * source.width + source_x) * 4;
                    let to = (((slot_y * texture.page_size + py) * width
                        + slot_x * texture.page_size + px) * 4) as usize;
                    rgba[to..to + 4].copy_from_slice(&source.rgba[from..from + 4]);
                }
            }
        }
        Ok(Self {
            texture: TextureData::new(width as usize, height as usize, rgba, "virtual-atlas")?,
            slots_x, slots_y, page_size: texture.page_size,
        })
    }
}

/// Sample a resident mip-0 page through the physical atlas.
pub fn sample_virtual(
    atlas: &TextureData, texture: &VirtualTexture, cache: &PageCache, u: f64, v: f64,
) -> Result<[u8; 4]> {
    let (pages_x, pages_y) = texture.pages_per_axis(0);
    let key = PageKey {
        mip: 0,
        x: ((u.clamp(0.0, 1.0) * pages_x as f64) as u32).min(pages_x - 1),
        y: ((v.clamp(0.0, 1.0) * pages_y as f64) as u32).min(pages_y - 1),
    };
    let slot = cache.slot(&key)
        .ok_or_else(|| KeystoneError::invalid("virtual page is not resident"))?;
    let slots_x = (cache.capacity() as f64).sqrt().ceil().max(1.0) as u32;
    let (mip_width, mip_height) = texture.mip_dimensions(0);
    let px = ((u * mip_width as f64) as u32 % texture.page_size) as usize;
    let py = ((v * mip_height as f64) as u32 % texture.page_size) as usize;
    let x = (slot % slots_x) as usize * texture.page_size as usize + px;
    let y = (slot / slots_x) as usize * texture.page_size as usize + py;
    let start = (y * atlas.width + x) * 4;
    let mut texel = [0u8; 4];
    texel.copy_from_slice(&atlas.rgba[start..start + 4]);
    Ok(texel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_texture_report_is_stable() {
        let texture = VirtualTexture::new("a", 64, 64, 16, 2, 4).unwrap();
        assert_eq!(texture.report(), VirtualTexture::from_json(&texture.to_json()).unwrap().report());
        assert!(VirtualTexture::new("a", 0, 64, 16, 2, 4).is_err());
    }

    #[test]
    fn empty_page_cache_has_no_slots() {
        assert!(PageCache::new(2).unwrap().report()["slots"].as_array().unwrap().is_empty());
    }
}
