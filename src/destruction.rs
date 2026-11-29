//! Deterministic Voronoi destruction with replayable sites and fragment state.
//!
//! Sites are derived from a seeded LCG, then each site's cell is carved out of
//! the plate rectangle by clipping against every perpendicular bisector. All
//! arithmetic is performed in a fixed order so JSON round-trips replay the
//! same fracture on every host.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const INV_2_53: f64 = 1.0 / 9007199254740992.0; // 2^-53
const LCG_A: u64 = 6364136223846793005;
const LCG_C: u64 = 1442695040888963407;
const MIX_A: u64 = 0x94D0_49BB_1331_11EB;

/// One seeded sample in `[0, 1)`, keyed by an index and a stream salt.
fn unit(seed: u64, i: usize, salt: u64) -> f64 {
    let state = seed
        .wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add((i as u64).wrapping_mul(LCG_A))
        .wrapping_mul(LCG_A)
        .wrapping_add(LCG_C);
    let mixed = (state ^ (state >> 27)).wrapping_mul(MIX_A);
    ((mixed ^ (mixed >> 31)) >> 11) as f64 * INV_2_53
}

type Point = (f64, f64);

/// Intersection of segment `p -> q` with a signed half-plane boundary.
fn bisector_crossing(p: Point, q: Point, fp: f64, fq: f64) -> Point {
    let denominator = fp - fq;
    if denominator.abs() < 1e-18 { return p; }
    let t = fp / denominator;
    (p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1))
}

/// Sutherland-Hodgman clip of `polygon` to `a*x + b*y + c <= 0`.
fn clip_half_plane(polygon: &[Point], a: f64, b: f64, c: f64) -> Vec<Point> {
    if polygon.is_empty() { return Vec::new(); }
    let mut output = Vec::with_capacity(polygon.len() + 1);
    let mut previous = polygon[polygon.len() - 1];
    let mut previous_distance = a * previous.0 + b * previous.1 + c;
    for &current in polygon {
        let distance = a * current.0 + b * current.1 + c;
        let previous_inside = previous_distance <= 0.0;
        let current_inside = distance <= 0.0;
        if current_inside {
            if !previous_inside {
                output.push(bisector_crossing(previous, current, previous_distance, distance));
            }
            output.push(current);
        } else if previous_inside {
            output.push(bisector_crossing(previous, current, previous_distance, distance));
        }
        previous = current;
        previous_distance = distance;
    }
    output
}

/// Serializable plate and fracture parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct DestructionSettings {
    width: f64,
    height: f64,
    cells: usize,
    seed: u64,
    drag: f64,
    restitution: f64,
    gravity: f64,
}

impl DestructionSettings {
    pub fn new(
        width: f64, height: f64, cells: usize, seed: u64, drag: f64,
        restitution: f64, gravity: f64,
    ) -> Result<Self> {
        if !width.is_finite() || width <= 0.0
            || !height.is_finite() || height <= 0.0
            || !(2..=64).contains(&cells)
            || !drag.is_finite() || !(0.0..=1.0).contains(&drag)
            || !restitution.is_finite() || !(0.0..=1.0).contains(&restitution)
            || !gravity.is_finite() || gravity < 0.0 {
            return Err(KeystoneError::invalid("destruction settings are invalid"));
        }
        Ok(Self { width, height, cells, seed, drag, restitution, gravity })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "cells": self.cells,
            "seed": self.seed,
            "drag": self.drag,
            "restitution": self.restitution,
            "gravity": self.gravity,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(
            number("width"),
            number("height"),
            value.get("cells").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
            number("drag"),
            number("restitution"),
            number("gravity"),
        )
    }

    pub fn width(&self) -> f64 { self.width }
    pub fn height(&self) -> f64 { self.height }
    pub fn cell_count(&self) -> usize { self.cells }
    pub fn seed(&self) -> u64 { self.seed }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "cells": self.cells})
    }
}

/// One moving Voronoi fragment. `area` is fixed from the initial partition.
#[derive(Debug, Clone, PartialEq)]
pub struct FractureCell {
    pub id: usize,
    pub cx: f64,
    pub cy: f64,
    pub vx: f64,
    pub vy: f64,
    pub area: f64,
}

impl FractureCell {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "cx": self.cx, "cy": self.cy,
            "vx": self.vx, "vy": self.vy, "area": self.area,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            let number = value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid(format!("fracture cell needs numeric {key}")))?;
            if !number.is_finite() {
                return Err(KeystoneError::invalid(format!("fracture cell {key} must be finite")));
            }
            Ok(number)
        };
        Ok(Self {
            id: value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("fracture cell needs an id"))? as usize,
            cx: number("cx")?,
            cy: number("cy")?,
            vx: number("vx")?,
            vy: number("vy")?,
            area: number("area")?,
        })
    }
}

/// Fixed-step Voronoi destruction runtime with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct DestructionRuntime {
    settings: DestructionSettings,
    cells: Vec<FractureCell>,
    time: f64,
    tick: u64,
}

impl DestructionRuntime {
    pub fn new(settings: DestructionSettings) -> Result<Self> {
        let (width, height, count, seed) =
            (settings.width, settings.height, settings.cells, settings.seed);

        // Stratified jitter keeps sites distinct and the partition well-shaped.
        let columns = (count as f64).sqrt().ceil() as usize;
        let rows = (count + columns - 1) / columns;
        let cell_width = width / columns as f64;
        let cell_height = height / rows as f64;
        let mut sites = Vec::with_capacity(count);
        for index in 0..count {
            let row = index / columns;
            let column = index % columns;
            sites.push((
                (column as f64 + 0.15 + 0.7 * unit(seed, index, 1)) * cell_width,
                (row as f64 + 0.15 + 0.7 * unit(seed, index, 2)) * cell_height,
            ));
        }

        let mut cells = Vec::with_capacity(count);
        for (index, &site) in sites.iter().enumerate() {
            let mut polygon = vec![(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
            for (other_index, &other) in sites.iter().enumerate() {
                if other_index == index { continue; }
                let a = other.0 - site.0;
                let b = other.1 - site.1;
                let scale = width.max(height).max(1e-12);
                if a * a + b * b < 1e-24 * scale * scale { continue; }
                let midpoint = ((site.0 + other.0) * 0.5, (site.1 + other.1) * 0.5);
                let c = -(a * midpoint.0 + b * midpoint.1);
                polygon = clip_half_plane(&polygon, a, b, c);
                if polygon.len() < 3 { break; }
            }

            let mut cx = 0.0;
            let mut cy = 0.0;
            for &(x, y) in &polygon {
                cx += x;
                cy += y;
            }
            let vertex_count = polygon.len();
            if vertex_count == 0 {
                return Err(KeystoneError::state("destruction cell has an empty polygon"));
            }
            let divisor = vertex_count as f64;
            cx /= divisor;
            cy /= divisor;

            let mut shoelace = 0.0;
            for offset in 0..vertex_count {
                let (x1, y1) = polygon[offset];
                let (x2, y2) = polygon[(offset + 1) % vertex_count];
                shoelace += x1 * y2 - x2 * y1;
            }
            cells.push(FractureCell {
                id: index, cx, cy, vx: 0.0, vy: 0.0, area: (shoelace * 0.5).abs(),
            });
        }

        Ok(Self { settings, cells, time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &DestructionSettings { &self.settings }
    pub fn cells(&self) -> &[FractureCell] { &self.cells }
    pub fn time(&self) -> f64 { self.time }

    /// Advance one fragment-integrating tick and return the new report.
    pub fn step(&mut self, dt: f64, impulse: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 || dt > 0.25 {
            return Err(KeystoneError::invalid("destruction step must be in (0.0, 0.25]"));
        }
        if !impulse.is_finite() {
            return Err(KeystoneError::invalid("destruction impulse must be finite"));
        }

        let seed = self.settings.seed;
        let gravity = self.settings.gravity;
        let drag = self.settings.drag;
        let restitution = self.settings.restitution;
        let width = self.settings.width;
        let height = self.settings.height;
        for cell in &mut self.cells {
            let scale = 0.5 + unit(seed, cell.id, 7);
            cell.vx += impulse * scale;
            cell.vy += (gravity - drag * cell.vy) * dt;
            if !cell.vx.is_finite() { cell.vx = 0.0; }
            if !cell.vy.is_finite() { cell.vy = 0.0; }
            cell.cx += cell.vx * dt;
            cell.cy += cell.vy * dt;
            if !cell.cx.is_finite() { cell.cx = width * 0.5; }
            if !cell.cy.is_finite() { cell.cy = height * 0.5; }
            if cell.cx < 0.0 {
                cell.cx = 0.0;
                cell.vx = -cell.vx * restitution;
            } else if cell.cx > width {
                cell.cx = width;
                cell.vx = -cell.vx * restitution;
            }
            if cell.cy < 0.0 {
                cell.cy = 0.0;
                cell.vy = -cell.vy * restitution;
            } else if cell.cy > height {
                cell.cy = height;
                cell.vy = -cell.vy * restitution;
            }
        }

        self.time += dt;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "cells": self.cells.iter().map(FractureCell::to_json).collect::<Vec<_>>(),
            "time": self.time,
            "tick": self.tick,
        })
    }

    /// Restore recorded state verbatim; the partition is never recomputed.
    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = DestructionSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("destruction settings required"))?,
        )?;
        let entries = value.get("cells").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("destruction cells must be an array"))?;
        let cells = entries.iter().map(FractureCell::from_json).collect::<Result<Vec<_>>>()?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !time.is_finite() {
            return Err(KeystoneError::invalid("destruction time must be finite"));
        }
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, cells, time, tick })
    }

    pub fn report(&self) -> Value {
        let area_sum: f64 = self.cells.iter().map(|cell| cell.area).sum();
        json!({
            "tick": self.tick,
            "time": self.time,
            "cells": self.cells.len(),
            "area_sum": area_sum,
            "seed": self.settings.seed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_restitution() {
        assert!(DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, -0.1, 9.81).is_err());
        assert!(DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 1.5, 9.81).is_err());
        assert!(DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, f64::NAN, 9.81).is_err());
        assert!(DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 1.0, 9.81).is_ok());
    }

    #[test]
    fn area_partition_is_complete() {
        let runtime = DestructionRuntime::new(
            DestructionSettings::new(8.0, 6.0, 12, 17, 0.98, 0.4, 9.81).unwrap(),
        ).unwrap();
        let area_sum: f64 = runtime.cells().iter().map(|cell| cell.area).sum();
        assert!((area_sum - 48.0).abs() < 1e-6, "area sum {area_sum} must cover the plate");
    }
}
