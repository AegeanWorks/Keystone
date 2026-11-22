//! Deterministic spatial-grid broadphase for nearby AABB candidates.
//! Port of `keystone.broadphase`.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::{aabb_overlap, AABB};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PROXY_CELLS: i64 = 100_000;

type Cell = (i64, i64, i64);

/// A uniform grid of AABB proxies with exact overlap filtering.
///
/// Results preserve insertion order so callers get deterministic output even
/// when several proxies share a cell.
pub struct SpatialGrid<K: Ord + Clone> {
    cell_size: f64,
    boxes: BTreeMap<K, AABB>,
    order: BTreeMap<K, usize>,
    cells: BTreeMap<Cell, BTreeSet<K>>,
    next_order: usize,
}

impl<K: Ord + Clone> SpatialGrid<K> {
    pub fn new(cell_size: f64) -> Result<Self> {
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(KeystoneError::invalid("cell_size must be positive and finite"));
        }
        Ok(Self {
            cell_size, boxes: BTreeMap::new(), order: BTreeMap::new(),
            cells: BTreeMap::new(), next_order: 0,
        })
    }

    pub fn len(&self) -> usize { self.boxes.len() }
    pub fn is_empty(&self) -> bool { self.boxes.is_empty() }

    pub fn get(&self, key: &K) -> Option<AABB> { self.boxes.get(key).copied() }

    fn cells_for(&self, box_: AABB) -> Result<Vec<Cell>> {
        let low = box_.low() / self.cell_size;
        let high = box_.high() / self.cell_size;
        let corners = [low.x, low.y, low.z, high.x, high.y, high.z];
        if !corners.iter().all(|v| v.is_finite()) {
            return Err(KeystoneError::invalid("broadphase bounds must be finite"));
        }
        let low_cell = (low.x.floor() as i64, low.y.floor() as i64, low.z.floor() as i64);
        let high_cell = (high.x.floor() as i64, high.y.floor() as i64, high.z.floor() as i64);
        let total = (high_cell.0 - low_cell.0 + 1) as i64
            * (high_cell.1 - low_cell.1 + 1) as i64
            * (high_cell.2 - low_cell.2 + 1) as i64;
        if total > MAX_PROXY_CELLS {
            return Err(KeystoneError::invalid(format!(
                "broadphase box spans {total} cells (limit {MAX_PROXY_CELLS})"
            )));
        }
        let mut out = Vec::with_capacity(total as usize);
        for x in low_cell.0..=high_cell.0 {
            for y in low_cell.1..=high_cell.1 {
                for z in low_cell.2..=high_cell.2 {
                    out.push((x, y, z));
                }
            }
        }
        Ok(out)
    }

    /// Insert or replace a proxy and its current bounds.
    pub fn insert(&mut self, key: K, box_: AABB) -> Result<()> {
        let cells = self.cells_for(box_)?;
        let order = match self.order.get(&key).copied() {
            Some(order) => { self.remove(&key); order }
            None => { let order = self.next_order; self.next_order += 1; order }
        };
        self.boxes.insert(key.clone(), box_);
        self.order.insert(key.clone(), order);
        for cell in cells {
            self.cells.entry(cell).or_default().insert(key.clone());
        }
        Ok(())
    }

    pub fn update(&mut self, key: K, box_: AABB) -> Result<()> {
        self.insert(key, box_)
    }

    pub fn remove(&mut self, key: &K) -> bool {
        let Some(box_) = self.boxes.remove(key) else { return false; };
        self.order.remove(key);
        if let Ok(cells) = self.cells_for(box_) {
            for cell in cells {
                if let Some(members) = self.cells.get_mut(&cell) {
                    members.remove(key);
                    if members.is_empty() { self.cells.remove(&cell); }
                }
            }
        }
        true
    }

    pub fn clear(&mut self) {
        self.boxes.clear();
        self.order.clear();
        self.cells.clear();
        self.next_order = 0;
    }

    /// Proxies whose bounds overlap `box_`, in insertion order.
    pub fn query(&self, box_: AABB) -> Vec<K> {
        let mut candidates = BTreeSet::new();
        match self.cells_for(box_) {
            Ok(cells) => {
                for cell in cells {
                    if let Some(members) = self.cells.get(&cell) {
                        candidates.extend(members.iter().cloned());
                    }
                }
            }
            Err(_) => candidates.extend(self.boxes.keys().cloned()),
        }
        let mut found: Vec<K> = candidates.into_iter()
            .filter(|key| aabb_overlap(self.boxes[key], box_))
            .collect();
        found.sort_by_key(|key| self.order[key]);
        found
    }

    pub fn query_point(&self, point: Vec3) -> Vec<K> {
        self.query(AABB::new(point, Vec3::ZERO).expect("zero-extent AABB is valid"))
    }

    /// Every exact overlapping proxy pair, once, in insertion order.
    pub fn pairs(&self) -> Vec<(K, K)> {
        let mut found = BTreeSet::new();
        for members in self.cells.values() {
            let ordered: Vec<K> = members.iter().cloned().collect();
            for (index, first) in ordered.iter().enumerate() {
                for second in ordered.iter().skip(index + 1) {
                    if !self.boxes.contains_key(first) || !self.boxes.contains_key(second) { continue; }
                    if !aabb_overlap(self.boxes[first], self.boxes[second]) { continue; }
                    let mut pair = (first.clone(), second.clone());
                    if self.order[&pair.0] > self.order[&pair.1] {
                        pair = (pair.1, pair.0);
                    }
                    found.insert(pair);
                }
            }
        }
        let mut out: Vec<(K, K)> = found.into_iter().collect();
        out.sort_by_key(|pair| (self.order[&pair.0], self.order[&pair.1]));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_query_and_pairs_respect_insertion_order() {
        let mut grid = SpatialGrid::new(2.0).unwrap();
        grid.insert("a", AABB::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.5, 0.5, 0.5)).unwrap()).unwrap();
        grid.insert("b", AABB::new(Vec3::new(0.5, 0.0, 0.0), Vec3::new(0.5, 0.5, 0.5)).unwrap()).unwrap();
        grid.insert("c", AABB::new(Vec3::new(10.0, 0.0, 0.0), Vec3::ONE).unwrap()).unwrap();
        assert_eq!(grid.len(), 3);
        assert_eq!(grid.query(AABB::new(Vec3::ZERO, Vec3::ONE).unwrap()), vec!["a", "b"]);
        assert_eq!(grid.pairs(), vec![("a", "b")]);
        assert!(grid.remove(&"b"));
        assert!(!grid.remove(&"b"));
        assert!(grid.pairs().is_empty());
    }

    #[test]
    fn update_moves_a_proxy_and_guards_bounds() {
        let mut grid = SpatialGrid::new(1.0).unwrap();
        grid.insert(1, AABB::new(Vec3::ZERO, Vec3::new(0.25, 0.25, 0.25)).unwrap()).unwrap();
        grid.update(1, AABB::new(Vec3::new(5.0, 0.0, 0.0), Vec3::new(0.25, 0.25, 0.25)).unwrap()).unwrap();
        assert!(grid.query_point(Vec3::ZERO).is_empty());
        assert_eq!(grid.query_point(Vec3::new(5.0, 0.0, 0.0)), vec![1]);
        assert!(SpatialGrid::<u32>::new(0.0).is_err());
        assert!(grid.insert(2, AABB::new(Vec3::ZERO, Vec3::new(1e6, 1e6, 1e6)).unwrap()).is_err());
    }
}
