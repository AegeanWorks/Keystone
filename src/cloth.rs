//! Deterministic Verlet cloth with replayable state and GPU-ready nodes.
//!
//! The grid is anchored by its top row; every other node integrates a damped
//! Verlet step and relaxes structural/shear constraints a fixed number of
//! passes per tick. All arithmetic is order-stable so JSON round-trips replay
//! the same frame on every host.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Serializable cloth grid settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ClothSettings {
    pub cols: usize,
    pub rows: usize,
    pub spacing: f64,
    pub damping: f64,
    pub gravity: f64,
    pub iterations: usize,
}

impl ClothSettings {
    pub fn new(
        cols: usize, rows: usize, spacing: f64, damping: f64, gravity: f64,
        iterations: usize,
    ) -> Result<Self> {
        if cols == 0 || rows == 0
            || !spacing.is_finite() || spacing <= 0.0
            || !damping.is_finite() || damping <= 0.0 || damping > 1.0
            || !gravity.is_finite() || gravity < 0.0
            || iterations == 0 {
            return Err(KeystoneError::invalid("cloth settings are invalid"));
        }
        Ok(Self { cols, rows, spacing, damping, gravity, iterations })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "cols": self.cols, "rows": self.rows, "spacing": self.spacing,
            "damping": self.damping, "gravity": self.gravity,
            "iterations": self.iterations,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("cols").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("rows").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("spacing").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("damping").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("gravity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("iterations").and_then(Value::as_u64).unwrap_or(0) as usize,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "cols": self.cols,
            "rows": self.rows,
            "nodes": self.cols.saturating_mul(self.rows),
        })
    }
}

/// One cloth particle. Pinned nodes never move during a step.
#[derive(Debug, Clone, PartialEq)]
pub struct ClothNode {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub pinned: bool,
}

impl ClothNode {
    pub fn to_json(&self) -> Value {
        json!({"x": self.x, "y": self.y, "z": self.z, "pinned": self.pinned})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| value.get(key).and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid(format!("cloth node needs numeric {key}")));
        let node = Self {
            x: number("x")?,
            y: number("y")?,
            z: number("z")?,
            pinned: value.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        };
        if !node.x.is_finite() || !node.y.is_finite() || !node.z.is_finite() {
            return Err(KeystoneError::invalid("cloth node coordinates must be finite"));
        }
        Ok(node)
    }
}

/// Fixed-step Verlet cloth runtime with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ClothRuntime {
    settings: ClothSettings,
    nodes: Vec<ClothNode>,
    previous: Vec<ClothNode>,
    time: f64,
    tick: u64,
}

impl ClothRuntime {
    pub fn new(settings: ClothSettings) -> Result<Self> {
        let mut nodes = Vec::with_capacity(settings.cols.saturating_mul(settings.rows));
        let half_cols = (settings.cols - 1) as f64 / 2.0;
        let half_rows = (settings.rows - 1) as f64 / 2.0;
        for r in 0..settings.rows {
            for c in 0..settings.cols {
                nodes.push(ClothNode {
                    x: (c as f64 - half_cols) * settings.spacing,
                    y: (half_rows - r as f64) * settings.spacing,
                    z: 0.0,
                    pinned: r == 0,
                });
            }
        }
        Ok(Self { settings, previous: nodes.clone(), nodes, time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &ClothSettings { &self.settings }
    pub fn nodes(&self) -> &[ClothNode] { &self.nodes }
    pub fn time(&self) -> f64 { self.time }

    /// Half-correct one constraint, leaving pinned endpoints untouched.
    fn relax(&mut self, a: usize, b: usize, rest: f64) {
        let dx = self.nodes[b].x - self.nodes[a].x;
        let dy = self.nodes[b].y - self.nodes[a].y;
        let dz = self.nodes[b].z - self.nodes[a].z;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        if !distance.is_finite() || distance <= 1e-12 { return; }
        let scale = 0.5 * (distance - rest) / distance;
        let (cx, cy, cz) = (dx * scale, dy * scale, dz * scale);
        if !self.nodes[a].pinned {
            self.nodes[a].x += cx;
            self.nodes[a].y += cy;
            self.nodes[a].z += cz;
        }
        if !self.nodes[b].pinned {
            self.nodes[b].x -= cx;
            self.nodes[b].y -= cy;
            self.nodes[b].z -= cz;
        }
    }

    pub fn step(&mut self, dt: f64, wind: Vec3) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 || dt > 0.25 {
            return Err(KeystoneError::invalid("cloth step must be in (0.0, 0.25]"));
        }
        wind.require_finite("cloth wind")?;

        let damping = self.settings.damping;
        let gravity = self.settings.gravity;
        let dt2 = dt * dt;
        for index in 0..self.nodes.len() {
            if self.nodes[index].pinned { continue; }
            let (px, py, pz) = (self.nodes[index].x, self.nodes[index].y, self.nodes[index].z);
            let (qx, qy, qz) = (
                self.previous[index].x, self.previous[index].y, self.previous[index].z,
            );
            let vx = (px - qx) * damping;
            let vy = (py - qy) * damping;
            let vz = (pz - qz) * damping;
            self.previous[index] = ClothNode {
                x: px, y: py, z: pz, pinned: self.nodes[index].pinned,
            };
            let node = &mut self.nodes[index];
            node.x += vx + wind.x * dt2;
            node.y += vy + (wind.y - gravity) * dt2;
            node.z += vz + wind.z * dt2;
        }

        let spacing = self.settings.spacing;
        let diagonal = spacing * std::f64::consts::SQRT_2;
        let cols = self.settings.cols;
        let rows = self.settings.rows;
        for _ in 0..self.settings.iterations {
            for r in 0..rows {
                for c in 0..cols {
                    let index = r * cols + c;
                    if c + 1 < cols { self.relax(index, index + 1, spacing); }
                    if r + 1 < rows {
                        self.relax(index, index + cols, spacing);
                        if c + 1 < cols { self.relax(index, index + cols + 1, diagonal); }
                        if c > 0 { self.relax(index, index + cols - 1, diagonal); }
                    }
                }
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
            "nodes": self.nodes.iter().map(ClothNode::to_json).collect::<Vec<_>>(),
            "previous": self.previous.iter().map(|node| json!([node.x, node.y, node.z])).collect::<Vec<_>>(),
            "time": self.time,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = ClothSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("cloth settings required"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        let entries = value.get("nodes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("cloth nodes must be an array"))?;
        if entries.len() != runtime.nodes.len() {
            return Err(KeystoneError::invalid("cloth node array has wrong size"));
        }
        for (index, entry) in entries.iter().enumerate() {
            runtime.nodes[index] = ClothNode::from_json(entry)?;
        }
        if let Some(entries) = value.get("previous").and_then(Value::as_array) {
            if entries.len() != runtime.previous.len() {
                return Err(KeystoneError::invalid("cloth previous array has wrong size"));
            }
            for (index, entry) in entries.iter().enumerate() {
                let pair = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("cloth previous must be a triple"))?;
                if pair.len() != 3 { return Err(KeystoneError::invalid("cloth previous needs three axes")); }
                runtime.previous[index].x = pair[0].as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cloth previous must be numeric"))?;
                runtime.previous[index].y = pair[1].as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cloth previous must be numeric"))?;
                runtime.previous[index].z = pair[2].as_f64()
                    .ok_or_else(|| KeystoneError::invalid("cloth previous must be numeric"))?;
            }
        } else {
            runtime.previous = runtime.nodes.clone();
        }
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !time.is_finite() {
            return Err(KeystoneError::invalid("cloth time must be finite"));
        }
        runtime.time = time;
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let count = self.nodes.len();
        let pinned = self.nodes.iter().filter(|node| node.pinned).count();
        let mut sum_z = 0.0;
        let mut max_speed = 0.0;
        for (node, previous) in self.nodes.iter().zip(self.previous.iter()) {
            sum_z += node.z;
            let dx = node.x - previous.x;
            let dy = node.y - previous.y;
            let dz = node.z - previous.z;
            let speed = (dx * dx + dy * dy + dz * dz).sqrt();
            if speed > max_speed { max_speed = speed; }
        }
        let mean_z = if count == 0 { 0.0 } else { sum_z / count as f64 };
        json!({
            "tick": self.tick,
            "time": self.time,
            "nodes": count,
            "pinned": pinned,
            "mean_z": mean_z,
            "max_speed": max_speed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_damping() {
        assert!(ClothSettings::new(4, 4, 0.25, 0.0, 9.81, 3).is_err());
        assert!(ClothSettings::new(4, 4, 0.25, 1.5, 9.81, 3).is_err());
        assert!(ClothSettings::new(4, 4, 0.25, f64::NAN, 9.81, 3).is_err());
        assert!(ClothSettings::new(4, 4, 0.25, 1.0, 9.81, 3).is_ok());
    }

    #[test]
    fn top_row_stays_pinned() {
        let settings = ClothSettings::new(4, 4, 0.25, 0.98, 9.81, 3).unwrap();
        let mut runtime = ClothRuntime::new(settings).unwrap();
        let initial: Vec<ClothNode> = runtime.nodes()[..4].to_vec();
        for _ in 0..10 {
            runtime.step(1.0 / 60.0, Vec3::new(1.0, 0.5, 0.2)).unwrap();
        }
        for (index, node) in runtime.nodes()[..4].iter().enumerate() {
            assert_eq!(*node, initial[index]);
        }
        assert_eq!(runtime.report()["pinned"], 4);
    }
}
