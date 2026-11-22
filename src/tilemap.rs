//! Grid tile maps: collision boxes, merged mesh and JSON documents.
//! Port of `keystone.tilemap`.

use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::math3d::Vec3;
use crate::mesh_builder::MeshBuilder;
use crate::physics::AABB;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub type Cell = (i64, i64);

/// An immutable grid of free and solid cells with one wall height.
#[derive(Debug, Clone, PartialEq)]
pub struct TileMap {
    pub width: i64,
    pub height: i64,
    pub tile_size: f64,
    pub origin: Vec3,
    pub solid: BTreeSet<Cell>,
    pub floor_color: Vec3,
    pub wall_color: Vec3,
    pub wall_height: f64,
}

impl Default for TileMap {
    fn default() -> Self {
        Self {
            width: 1, height: 1, tile_size: 1.0, origin: Vec3::ZERO,
            solid: BTreeSet::new(),
            floor_color: Vec3::new(0.30, 0.33, 0.38),
            wall_color: Vec3::new(0.55, 0.45, 0.35),
            wall_height: 1.0,
        }
    }
}

impl TileMap {
    pub fn new(width: i64, height: i64, solid: BTreeSet<Cell>) -> Result<Self> {
        if width < 1 || height < 1 { return Err(KeystoneError::invalid("tile map dimensions must be positive")); }
        let map = Self { width, height, solid, ..Self::default() };
        for cell in &map.solid {
            if !map.in_bounds(*cell) { return Err(KeystoneError::invalid(format!("solid cell {cell:?} is outside the grid"))); }
        }
        if map.tile_size <= 0.0 || map.wall_height <= 0.0 { return Err(KeystoneError::invalid("tile size and wall height must be positive")); }
        map.floor_color.require_finite("floor color")?;
        map.wall_color.require_finite("wall color")?;
        Ok(map)
    }

    pub fn in_bounds(&self, cell: Cell) -> bool {
        0 <= cell.0 && cell.0 < self.width && 0 <= cell.1 && cell.1 < self.height
    }
    pub fn is_solid(&self, cell: Cell) -> bool { self.in_bounds(cell) && self.solid.contains(&cell) }

    pub fn cell_center(&self, cell: Cell) -> Result<Vec3> {
        if !self.in_bounds(cell) { return Err(KeystoneError::invalid(format!("cell {cell:?} is outside the grid"))); }
        Ok(Vec3::new(
            self.origin.x + (cell.0 as f64 + 0.5) * self.tile_size,
            self.origin.y,
            self.origin.z + (cell.1 as f64 + 0.5) * self.tile_size,
        ))
    }

    /// Return a copy with one cell made solid or free.
    pub fn with_cell(&self, cell: Cell, solid: bool) -> Result<Self> {
        if !self.in_bounds(cell) { return Err(KeystoneError::invalid("cell is outside the grid")); }
        let mut cells = self.solid.clone();
        if solid { cells.insert(cell); } else { cells.remove(&cell); }
        Self::new(self.width, self.height, cells)
    }

    /// One world AABB per solid cell, ordered by cell y then x.
    pub fn colliders(&self) -> Vec<AABB> {
        let half = Vec3::new(self.tile_size / 2.0, self.wall_height / 2.0, self.tile_size / 2.0);
        self.solid.iter().filter(|cell| self.in_bounds(**cell)).map(|(x, y)| {
            AABB::new(
                Vec3::new(
                    self.origin.x + (*x as f64 + 0.5) * self.tile_size,
                    self.origin.y + self.wall_height / 2.0,
                    self.origin.z + (*y as f64 + 0.5) * self.tile_size,
                ),
                half,
            ).expect("valid tile collider")
        }).collect()
    }

    /// Merge a floor quad per free cell and a wall box per solid cell.
    pub fn mesh(&self) -> Result<MeshData> {
        let mut builder = MeshBuilder::new();
        let floor = self.floor_color.as_array();
        let wall = self.wall_color.as_array();
        let size = self.tile_size;
        for y in 0..self.height {
            for x in 0..self.width {
                let cx = self.origin.x + (x as f64 + 0.5) * size;
                let cz = self.origin.z + (y as f64 + 0.5) * size;
                if self.is_solid((x, y)) {
                    builder.add_box(
                        [cx, self.origin.y + self.wall_height / 2.0, cz],
                        [size, self.wall_height, size], wall,
                    )?;
                    continue;
                }
                let (x0, x1) = (cx - size / 2.0, cx + size / 2.0);
                let (z0, z1) = (cz - size / 2.0, cz + size / 2.0);
                builder.add_quad(
                    [x0, self.origin.y, z0], [x0, self.origin.y, z1],
                    [x1, self.origin.y, z1], [x1, self.origin.y, z0], floor,
                )?;
            }
        }
        builder.build()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "width": self.width, "height": self.height,
            "tile_size": self.tile_size,
            "origin": self.origin.as_array(),
            "solid": self.solid.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
            "floor_color": self.floor_color.as_array(),
            "wall_color": self.wall_color.as_array(),
            "wall_height": self.wall_height,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("tile map document must be a mapping"))?;
        let allowed = ["schema", "width", "height", "tile_size", "origin", "solid", "floor_color", "wall_color", "wall_height"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("tile map document has unknown fields: {key}")));
        }
        let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(1);
        if schema != 1 { return Err(KeystoneError::invalid("unsupported tile map document schema")); }
        let width = obj.get("width").and_then(Value::as_i64).unwrap_or(0);
        let height = obj.get("height").and_then(Value::as_i64).unwrap_or(0);
        let mut map = Self::new(width, height, BTreeSet::new())?;
        if let Some(Value::Number(n)) = obj.get("tile_size") { map.tile_size = n.as_f64().unwrap_or(f64::NAN); }
        if let Some(Value::Array(items)) = obj.get("origin") {
            if items.len() == 3 {
                let v: Result<Vec<f64>> = items.iter().map(|x| x.as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| KeystoneError::invalid("tile map origin must be finite"))).collect();
                let v = v?;
                map.origin = Vec3::new(v[0], v[1], v[2]);
            }
        }
        if let Some(Value::Array(items)) = obj.get("solid") {
            for item in items {
                let pair = item.as_array().ok_or_else(|| KeystoneError::invalid("solid cells must be pairs"))?;
                if pair.len() != 2 { return Err(KeystoneError::invalid("solid cells must be pairs")); }
                let cell = (pair[0].as_i64().unwrap_or(0), pair[1].as_i64().unwrap_or(0));
                if !map.in_bounds(cell) { return Err(KeystoneError::invalid("solid cell is outside the grid")); }
                map.solid.insert(cell);
            }
        }
        let vec = |key: &str, default: Vec3| -> Result<Vec3> {
            match obj.get(key) {
                Some(Value::Array(items)) if items.len() == 3 => {
                    let v: Result<Vec<f64>> = items.iter().map(|x| x.as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| KeystoneError::invalid(format!("tile map {key} must be finite")))).collect();
                    let v = v?;
                    Ok(Vec3::new(v[0], v[1], v[2]))
                }
                None => Ok(default),
                _ => Err(KeystoneError::invalid(format!("tile map {key} must have three values"))),
            }
        };
        map.floor_color = vec("floor_color", map.floor_color)?;
        map.wall_color = vec("wall_color", map.wall_color)?;
        if let Some(Value::Number(n)) = obj.get("wall_height") { map.wall_height = n.as_f64().unwrap_or(f64::NAN); }
        if map.tile_size <= 0.0 || map.wall_height <= 0.0 { return Err(KeystoneError::invalid("tile size and wall height must be positive")); }
        Ok(map)
    }
}

/// A JSON-safe summary of a tile map.
pub fn tilemap_report(map: &TileMap) -> Value {
    json!({
        "schema": 1,
        "width": map.width, "height": map.height,
        "tile_size": map.tile_size,
        "wall_height": map.wall_height,
        "solid": map.solid.len(),
        "free": map.width * map.height - map.solid.len() as i64,
        "bounds": {
            "min": [map.origin.x, map.origin.y, map.origin.z],
            "max": [
                map.origin.x + map.width as f64 * map.tile_size,
                map.origin.y + map.wall_height,
                map.origin.z + map.height as f64 * map.tile_size,
            ],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_colliders_and_mesh() {
        let mut map = TileMap::new(3, 2, BTreeSet::new()).unwrap();
        map = map.with_cell((1, 0), true).unwrap();
        assert!(map.is_solid((1, 0)));
        assert_eq!(map.colliders().len(), 1);
        let mesh = map.mesh().unwrap();
        // 5 free floor quads + 1 solid wall box = 10 + 12 triangles.
        assert_eq!(mesh.triangle_count(), 22);
        assert_eq!(tilemap_report(&map)["solid"], 1);
        assert_eq!(TileMap::from_json(&map.to_json()).unwrap(), map);
        assert!(map.with_cell((9, 9), true).is_err());
    }
}
