//! Deterministic A* pathfinding over a bounded 4- or 8-connected grid.
//! Port of `keystone.pathfinding`.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};

pub type Cell = (i64, i64);

const NEIGHBOURS_4: [Cell; 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
const NEIGHBOURS_8: [Cell; 8] = [
    (1, 0), (1, 1), (0, 1), (-1, 1),
    (-1, 0), (-1, -1), (0, -1), (1, -1),
];
const SQRT2: f64 = std::f64::consts::SQRT_2;
const EPSILON: f64 = 1e-12;

/// A bounded grid with immutable blocked cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavGrid {
    pub width: i64,
    pub height: i64,
    pub blocked: HashSet<Cell>,
}

impl NavGrid {
    pub fn new(width: i64, height: i64, blocked: HashSet<Cell>) -> Result<Self> {
        if width < 1 { return Err(KeystoneError::invalid("nav grid width must be a positive integer")); }
        if height < 1 { return Err(KeystoneError::invalid("nav grid height must be a positive integer")); }
        for cell in &blocked {
            if !(0 <= cell.0 && cell.0 < width && 0 <= cell.1 && cell.1 < height) {
                return Err(KeystoneError::invalid(format!("blocked cell {cell:?} is outside the grid")));
            }
        }
        Ok(Self { width, height, blocked })
    }

    pub fn empty(width: i64, height: i64) -> Result<Self> {
        Self::new(width, height, HashSet::new())
    }

    pub fn in_bounds(&self, cell: Cell) -> bool {
        0 <= cell.0 && cell.0 < self.width && 0 <= cell.1 && cell.1 < self.height
    }

    pub fn is_open(&self, cell: Cell) -> bool {
        self.in_bounds(cell) && !self.blocked.contains(&cell)
    }

    pub fn with_blocked(&self, cells: &[Cell]) -> Result<Self> {
        let mut next = self.blocked.clone();
        next.extend(cells.iter().copied());
        Self::new(self.width, self.height, next)
    }

    pub fn with_open(&self, cells: &[Cell]) -> Result<Self> {
        let mut next = self.blocked.clone();
        for cell in cells { next.remove(cell); }
        Self::new(self.width, self.height, next)
    }

    pub fn to_json(&self) -> Value {
        let mut blocked: Vec<Cell> = self.blocked.iter().copied().collect();
        blocked.sort();
        json!({
            "schema": 1,
            "width": self.width,
            "height": self.height,
            "blocked": blocked.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| {
            KeystoneError::invalid("nav grid document must be a mapping")
        })?;
        let schema = match obj.get("schema") {
            None => 1,
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
            _ => return Err(KeystoneError::invalid("unsupported nav grid schema")),
        };
        if schema != 1 { return Err(KeystoneError::invalid("unsupported nav grid schema")); }
        let int = |key: &str| -> Result<i64> {
            match obj.get(key) {
                Some(Value::Number(n)) => n.as_i64().filter(|v| *v >= 1)
                    .ok_or_else(|| KeystoneError::invalid(format!("nav grid document {key} must be a positive integer"))),
                _ => Err(KeystoneError::invalid(format!("nav grid document {key} must be a positive integer"))),
            }
        };
        let blocked_raw = match obj.get("blocked") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items.clone(),
            _ => return Err(KeystoneError::invalid("nav grid document blocked cells must be a list")),
        };
        let mut blocked = HashSet::new();
        let mut seen = HashSet::new();
        for pair in blocked_raw {
            let arr = pair.as_array().ok_or_else(|| {
                KeystoneError::invalid("nav grid document blocked cells must be [x, y] integer pairs")
            })?;
            if arr.len() != 2 {
                return Err(KeystoneError::invalid("nav grid document blocked cells must be [x, y] integer pairs"));
            }
            let cell = (
                arr[0].as_i64().ok_or_else(|| KeystoneError::invalid("blocked cell x must be an integer"))?,
                arr[1].as_i64().ok_or_else(|| KeystoneError::invalid("blocked cell y must be an integer"))?,
            );
            if !seen.insert(cell) {
                return Err(KeystoneError::invalid(format!("nav grid document repeats blocked cell {cell:?}")));
            }
            blocked.insert(cell);
        }
        Self::new(int("width")?, int("height")?, blocked)
    }
}

/// The outcome of one search: the route, its cost and the expansion count.
#[derive(Debug, Clone, PartialEq)]
pub struct PathResult {
    pub start: Cell,
    pub goal: Cell,
    pub path: Vec<Cell>,
    pub expanded: usize,
    pub cost: f64,
}

impl PathResult {
    pub fn found(&self) -> bool {
        !self.path.is_empty() && self.path[0] == self.start && self.path[self.path.len() - 1] == self.goal
    }
}

fn heuristic(cell: Cell, goal: Cell, diagonal: bool) -> f64 {
    let dx = (goal.0 - cell.0).abs();
    let dy = (goal.1 - cell.1).abs();
    if diagonal { (dx + dy) as f64 + (SQRT2 - 2.0) * (dx.min(dy) as f64) }
    else { (dx + dy) as f64 }
}

#[derive(Clone, Copy)]
struct OrdF64(f64);
impl PartialEq for OrdF64 {
    fn eq(&self, other: &Self) -> bool { self.0.to_bits() == other.0.to_bits() }
}
impl Eq for OrdF64 {}
impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}
impl Ord for OrdF64 {
    fn cmp(&self, other: &Self) -> Ordering { self.0.total_cmp(&other.0) }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct QueueItem(OrdF64, OrdF64, OrdF64, i64, i64);

/// Search from `start` to `goal`. Ties break on `(x, y)` exactly like Python.
pub fn find_path(grid: &NavGrid, start: Cell, goal: Cell, diagonal: bool) -> Result<PathResult> {
    for (label, cell) in [("start", start), ("goal", goal)] {
        if !grid.in_bounds(cell) {
            return Err(KeystoneError::invalid(format!("{label} {cell:?} is outside the grid")));
        }
    }
    if !grid.is_open(start) {
        return Err(KeystoneError::invalid(format!("start {start:?} is blocked")));
    }
    if !grid.is_open(goal) {
        return Ok(PathResult { start, goal, path: Vec::new(), expanded: 0, cost: 0.0 });
    }
    if start == goal {
        return Ok(PathResult { start, goal, path: vec![start], expanded: 1, cost: 0.0 });
    }
    let neighbours = if diagonal { &NEIGHBOURS_8[..] } else { &NEIGHBOURS_4[..] };
    let mut g_score: HashMap<Cell, f64> = HashMap::new();
    g_score.insert(start, 0.0);
    let mut came_from: HashMap<Cell, Cell> = HashMap::new();
    let start_h = heuristic(start, goal, diagonal);
    let mut heap = BinaryHeap::new();
    heap.push(Reverse(QueueItem(
        OrdF64(start_h), OrdF64(start_h), OrdF64(0.0), start.0, start.1,
    )));
    let mut expanded = 0usize;
    while let Some(Reverse(item)) = heap.pop() {
        let cell = (item.3, item.4);
        let current_g = item.2.0;
        let best = match g_score.get(&cell) {
            Some(v) => *v,
            None => continue,
        };
        if current_g > best + EPSILON { continue; }
        expanded += 1;
        if cell == goal {
            let mut path = vec![goal];
            let mut cursor = goal;
            while let Some(parent) = came_from.get(&cursor) {
                cursor = *parent;
                path.push(cursor);
            }
            path.reverse();
            return Ok(PathResult { start, goal, path, expanded, cost: best });
        }
        for (dx, dy) in neighbours {
            let (dx, dy) = (*dx, *dy);
            let neighbour = (cell.0 + dx, cell.1 + dy);
            if !grid.is_open(neighbour) { continue; }
            if dx != 0 && dy != 0
                && !(grid.is_open((cell.0 + dx, cell.1)) && grid.is_open((cell.0, cell.1 + dy))) {
                continue;
            }
            let step = if dx != 0 && dy != 0 { SQRT2 } else { 1.0 };
            let tentative = best + step;
            if tentative < g_score.get(&neighbour).copied().unwrap_or(f64::INFINITY) - EPSILON {
                g_score.insert(neighbour, tentative);
                came_from.insert(neighbour, cell);
                let estimate = heuristic(neighbour, goal, diagonal);
                heap.push(Reverse(QueueItem(
                    OrdF64(tentative + estimate), OrdF64(estimate), OrdF64(tentative),
                    neighbour.0, neighbour.1,
                )));
            }
        }
    }
    Ok(PathResult { start, goal, path: Vec::new(), expanded, cost: 0.0 })
}

/// Cells crossed by the segment between two cell centres (DDA).
fn line_cells(start: Cell, goal: Cell) -> Vec<Cell> {
    let x0 = start.0 as f64 + 0.5;
    let y0 = start.1 as f64 + 0.5;
    let dx = goal.0 - start.0;
    let dy = goal.1 - start.1;
    if dx == 0 && dy == 0 { return vec![start]; }
    let step_x = if dx > 0 { 1 } else { -1 };
    let step_y = if dy > 0 { 1 } else { -1 };
    let infinity = f64::INFINITY;
    let delta_x = if dx != 0 { (1.0 / dx as f64).abs() } else { infinity };
    let delta_y = if dy != 0 { (1.0 / dy as f64).abs() } else { infinity };
    let max_x = if dx > 0 { ((start.0 + 1) as f64 - x0) / dx as f64 }
        else if dx < 0 { (start.0 as f64 - x0) / dx as f64 }
        else { infinity };
    let max_y = if dy > 0 { ((start.1 + 1) as f64 - y0) / dy as f64 }
        else if dy < 0 { (start.1 as f64 - y0) / dy as f64 }
        else { infinity };
    let mut cells = vec![start];
    let mut cell = start;
    let (mut t_max_x, mut t_max_y) = (max_x, max_y);
    let mut guard = 4 * (dx.abs() + dy.abs() + 2);
    while cell != goal && guard > 0 {
        guard -= 1;
        if (t_max_x - t_max_y).abs() <= 1e-12 {
            cell = (cell.0 + step_x, cell.1 + step_y);
            t_max_x += delta_x;
            t_max_y += delta_y;
        } else if t_max_x < t_max_y {
            cell = (cell.0 + step_x, cell.1);
            t_max_x += delta_x;
        } else {
            cell = (cell.0, cell.1 + step_y);
            t_max_y += delta_y;
        }
        cells.push(cell);
    }
    cells
}

/// Whether a straight segment between two open cells crosses only open cells.
pub fn line_of_sight(grid: &NavGrid, start: Cell, goal: Cell) -> bool {
    for (label, cell) in [("line start", start), ("line goal", goal)] {
        if !grid.in_bounds(cell) {
            return false;
        }
        let _ = label;
    }
    if !grid.is_open(start) || !grid.is_open(goal) { return false; }
    let cells = line_cells(start, goal);
    if cells.iter().any(|cell| !grid.is_open(*cell)) { return false; }
    for pair in cells.windows(2) {
        let before = pair[0];
        let after = pair[1];
        let dx = after.0 - before.0;
        let dy = after.1 - before.1;
        if dx != 0 && dy != 0
            && !(grid.is_open((before.0 + dx, before.1)) && grid.is_open((before.0, before.1 + dy))) {
            return false;
        }
    }
    true
}

/// Greedily drop waypoints whose straight replacement stays visible.
pub fn smooth_path(grid: &NavGrid, path: &[Cell]) -> Result<Vec<Cell>> {
    let mut cells = Vec::new();
    for cell in path {
        if !grid.in_bounds(*cell) {
            return Err(KeystoneError::invalid(format!("path cell {cell:?} is outside the grid")));
        }
        if !grid.is_open(*cell) {
            return Err(KeystoneError::invalid(format!("path cell {cell:?} is blocked")));
        }
        cells.push(*cell);
    }
    if cells.len() <= 2 { return Ok(cells); }
    let mut result = vec![cells[0]];
    let mut anchor = 0usize;
    let last = cells.len() - 1;
    while anchor < last {
        let mut target = last;
        let mut chosen = anchor + 1;
        while target > anchor + 1 {
            if line_of_sight(grid, cells[anchor], cells[target]) {
                chosen = target;
                break;
            }
            target -= 1;
        }
        result.push(cells[chosen]);
        anchor = chosen;
    }
    Ok(result)
}

/// A JSON-safe summary of one search for frame or agent reports.
pub fn path_report(result: &PathResult) -> Value {
    let path: Vec<Value> = result.path.iter().map(|(x, y)| json!([x, y])).collect();
    json!({
        "schema": 1,
        "found": result.found(),
        "start": [result.start.0, result.start.1],
        "goal": [result.goal.0, result.goal.1],
        "path": path,
        "steps": path.len().saturating_sub(1),
        "cost": (result.cost * 1e6).round() / 1e6,
        "expanded": result.expanded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_round_trip_and_validation() {
        let grid = NavGrid::new(4, 3, [(1, 1), (2, 1)].into_iter().collect()).unwrap();
        let doc = grid.to_json();
        assert_eq!(NavGrid::from_json(&doc).unwrap(), grid);
        assert!(!grid.is_open((1, 1)));
        assert!(grid.with_blocked(&[(0, 0)]).unwrap().blocked.len() == 3);
        assert!(NavGrid::new(0, 3, HashSet::new()).is_err());
    }

    #[test]
    fn astar_finds_deterministic_route() {
        let grid = NavGrid::new(6, 6, [(1, 0), (1, 1), (1, 2), (1, 3)].into_iter().collect()).unwrap();
        let a = find_path(&grid, (0, 0), (3, 0), false).unwrap();
        let b = find_path(&grid, (0, 0), (3, 0), false).unwrap();
        assert_eq!(a, b);
        assert!(a.found());
        assert!(a.path.len() > 4);
        assert!(a.path.contains(&(0, 4)) || a.path.contains(&(0, 5)));
        let report = path_report(&a);
        assert_eq!(report["found"], true);

        let blocked_goal = find_path(&grid, (0, 0), (1, 1), false).unwrap();
        assert!(!blocked_goal.found());
        assert_eq!(find_path(&grid, (0, 0), (0, 0), false).unwrap().path, vec![(0, 0)]);
    }

    #[test]
    fn diagonal_corner_rule_and_smoothing() {
        let grid = NavGrid::new(3, 3, [(1, 0), (0, 1)].into_iter().collect()).unwrap();
        assert!(!line_of_sight(&grid, (0, 0), (1, 1)));
        let open = NavGrid::empty(6, 6).unwrap();
        assert!(line_of_sight(&open, (0, 0), (2, 2)));
        let straight = find_path(&open, (0, 0), (4, 0), false).unwrap();
        let smoothed = smooth_path(&open, &straight.path).unwrap();
        assert_eq!(smoothed, vec![(0, 0), (4, 0)]);
    }
}
