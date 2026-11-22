//! Nav-grid authoring from collision boxes and scene meshes.
//! Port of `keystone.nav_authoring`.

use crate::culling::world_bounds;
use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::pathfinding::NavGrid;
use crate::persistence::{read_json, write_json_atomic};
use crate::physics::AABB;
use crate::scene::{Scene, OVERLAY_LAYER};
use std::collections::HashSet;
use std::path::Path;

/// Rasterize collision boxes into an XZ nav grid.
pub fn grid_from_boxes(
    width: i64, height: i64, boxes: &[AABB], cell_size: f64,
    origin: Option<Vec3>, clearance: f64,
) -> Result<NavGrid> {
    if width < 1 || height < 1 { return Err(KeystoneError::invalid("nav grid dimensions must be positive")); }
    if !cell_size.is_finite() || cell_size <= 0.0 { return Err(KeystoneError::invalid("cell size must be positive")); }
    if !clearance.is_finite() || clearance < 0.0 { return Err(KeystoneError::invalid("clearance must be non-negative")); }
    let start = origin.unwrap_or(Vec3::ZERO);
    start.require_finite("grid origin")?;
    let mut blocked = HashSet::new();
    for y in 0..height {
        let centre_z = start.z + (y as f64 + 0.5) * cell_size;
        for x in 0..width {
            let centre_x = start.x + (x as f64 + 0.5) * cell_size;
            for box_ in boxes {
                if (centre_x - box_.center.x).abs() <= box_.half_extents.x + clearance
                    && (centre_z - box_.center.z).abs() <= box_.half_extents.z + clearance {
                    blocked.insert((x, y));
                    break;
                }
            }
        }
    }
    NavGrid::new(width, height, blocked)
}

/// One world AABB per visible world-space mesh node.
pub fn scene_boxes(scene: &Scene, layer: Option<&str>) -> Result<Vec<AABB>> {
    if let Some(layer) = layer {
        if layer.trim().is_empty() { return Err(KeystoneError::invalid("scene box layer must be non-blank")); }
    }
    let mut boxes = Vec::new();
    for node in scene.nodes() {
        if !node.visible || node.layer == OVERLAY_LAYER { continue; }
        if let Some(layer) = layer { if node.layer != layer { continue; } }
        let Some(mesh) = &node.mesh else { continue; };
        let (low, high) = world_bounds(mesh, node.transform.matrix()?)?;
        boxes.push(AABB::new(
            Vec3::new((low.x + high.x) * 0.5, (low.y + high.y) * 0.5, (low.z + high.z) * 0.5),
            Vec3::new((high.x - low.x) * 0.5, (high.y - low.y) * 0.5, (high.z - low.z) * 0.5),
        )?);
    }
    Ok(boxes)
}

/// Load a schema-1 nav grid document.
pub fn read_navgrid(path: impl AsRef<Path>) -> Result<NavGrid> {
    NavGrid::from_json(&read_json(path.as_ref())?)
}

/// Write a nav grid as an atomic JSON document.
pub fn write_navgrid(path: impl AsRef<Path>, grid: &NavGrid) -> Result<()> {
    write_json_atomic(path, &grid.to_json(), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;
    use crate::scene::Node;

    #[test]
    fn rasterizes_boxes_and_scene_meshes() {
        let wall = AABB::new(Vec3::new(1.5, 0.5, 0.5), Vec3::new(0.4, 0.5, 0.4)).unwrap();
        let grid = grid_from_boxes(3, 2, &[wall], 1.0, None, 0.0).unwrap();
        assert!(grid.is_open((0, 0)));
        assert!(!grid.is_open((1, 0)));
        assert!(grid_from_boxes(2, 2, &[], 0.0, None, 0.0).is_err());

        let mut scene = Scene::new("demo");
        let mut node = Node::new("wall").with_id("wall").unwrap();
        node.mesh = Some(primitives::cube_default());
        scene.add(node).unwrap();
        assert_eq!(scene_boxes(&scene, None).unwrap().len(), 1);
        assert!(scene_boxes(&scene, Some("other")).unwrap().is_empty());
    }

    #[test]
    fn persists_nav_grid() {
        let dir = std::env::temp_dir().join(format!("keystone_navgrid_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nav.json");
        let grid = NavGrid::new(4, 4, [(1, 1), (2, 2)].into_iter().collect()).unwrap();
        write_navgrid(&path, &grid).unwrap();
        assert_eq!(read_navgrid(&path).unwrap(), grid);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
