//! Deterministic, CPU-only projectile ballistics with capped replayable state.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const SCHEMA_VERSION: u64 = 1;

fn finite(value: f64, label: &str) -> Result<f64> {
    if !value.is_finite() {
        return Err(KeystoneError::invalid(format!("projectile {label} must be finite")));
    }
    Ok(value)
}

fn read_f64(value: &Value, key: &str) -> Result<f64> {
    let raw = value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("projectile state needs numeric {key}")))?;
    finite(raw, key)
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("projectile state needs integer {key}")))
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let raw = read_u64(value, key)?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("projectile {key} is too large")))
}

fn read_u32(value: &Value, key: &str) -> Result<u32> {
    let raw = read_u64(value, key)?;
    u32::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("projectile {key} is too large")))
}

/// One ballistic projectile. All components are finite when created by spawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Projectile {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
}

impl Projectile {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "x": self.x,
            "y": self.y,
            "z": self.z,
            "vx": self.vx,
            "vy": self.vy,
            "vz": self.vz,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            id: read_u32(value, "id")?,
            x: read_f64(value, "x")?,
            y: read_f64(value, "y")?,
            z: read_f64(value, "z")?,
            vx: read_f64(value, "vx")?,
            vy: read_f64(value, "vy")?,
            vz: read_f64(value, "vz")?,
        })
    }
}

/// Physics constants. Gravity is non-positive, drag is linear in [0, 1].
#[derive(Debug, Clone, PartialEq)]
pub struct BallisticSettings {
    pub max_projectiles: usize,
    pub gravity: f64,
    pub drag: f64,
    pub max_speed: f64,
}

impl BallisticSettings {
    pub fn new(max_projectiles: usize, gravity: f64, drag: f64, max_speed: f64) -> Result<Self> {
        if max_projectiles == 0 {
            return Err(KeystoneError::invalid("projectile capacity must be positive"));
        }
        if !gravity.is_finite() || gravity > 0.0 {
            return Err(KeystoneError::invalid("projectile gravity must be finite and <= 0"));
        }
        if !drag.is_finite() || !(0.0..=1.0).contains(&drag) {
            return Err(KeystoneError::invalid("projectile drag must be finite and in [0, 1]"));
        }
        if !max_speed.is_finite() || max_speed <= 0.0 {
            return Err(KeystoneError::invalid("projectile max_speed must be finite and positive"));
        }
        Ok(Self { max_projectiles, gravity, drag, max_speed })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_projectiles": self.max_projectiles,
            "gravity": self.gravity,
            "drag": self.drag,
            "max_speed": self.max_speed,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            read_usize(value, "max_projectiles")?,
            read_f64(value, "gravity")?,
            read_f64(value, "drag")?,
            read_f64(value, "max_speed")?,
        )
    }

    /// Engine-facing summary: drag is a tuning detail and is omitted here.
    pub fn report(&self) -> Value {
        json!({
            "max_projectiles": self.max_projectiles,
            "gravity": self.gravity,
            "max_speed": self.max_speed,
        })
    }
}

/// Fixed-capacity projectile state, advanced in spawn order with no hidden state.
pub struct BallisticRuntime {
    settings: BallisticSettings,
    projectiles: Vec<Projectile>,
    tick: u64,
    next_id: u32,
}

impl BallisticRuntime {
    pub fn new(settings: BallisticSettings) -> Self {
        Self { settings, projectiles: Vec::new(), tick: 0, next_id: 1 }
    }

    pub fn settings(&self) -> &BallisticSettings { &self.settings }

    pub fn projectiles(&self) -> &[Projectile] { &self.projectiles }

    /// Spawn a projectile and return its monotonically increasing id.
    pub fn spawn(&mut self, x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64) -> Result<u32> {
        let x = finite(x, "x")?;
        let y = finite(y, "y")?;
        let z = finite(z, "z")?;
        let vx = finite(vx, "vx")?;
        let vy = finite(vy, "vy")?;
        let vz = finite(vz, "vz")?;
        let speed = vx.hypot(vy).hypot(vz);
        if !speed.is_finite() || speed > self.settings.max_speed {
            return Err(KeystoneError::invalid("projectile speed exceeds max_speed"));
        }
        if self.projectiles.len() >= self.settings.max_projectiles {
            return Err(KeystoneError::invalid("projectile capacity reached"));
        }
        let id = self.next_id;
        self.next_id = id.checked_add(1)
            .ok_or_else(|| KeystoneError::invalid("projectile id space exhausted"))?;
        self.projectiles.push(Projectile { id, x, y, z, vx, vy, vz });
        Ok(id)
    }

    /// Advance every projectile by dt in spawn order and return the report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 || dt > 10.0 {
            return Err(KeystoneError::invalid("projectile step needs 0 < dt <= 10.0"));
        }
        let drag_scale = 1.0 - self.settings.drag;
        let gravity_step = self.settings.gravity * dt;
        let mut advanced = self.projectiles.clone();
        for projectile in &mut advanced {
            let vx = finite(projectile.vx * drag_scale, "vx")?;
            let vy = finite(projectile.vy * drag_scale + gravity_step, "vy")?;
            let vz = finite(projectile.vz * drag_scale, "vz")?;
            let x = finite(projectile.x + vx * dt, "x")?;
            let y = finite(projectile.y + vy * dt, "y")?;
            let z = finite(projectile.z + vz * dt, "z")?;
            projectile.vx = vx;
            projectile.vy = vy;
            projectile.vz = vz;
            projectile.x = x;
            projectile.y = y;
            projectile.z = z;
        }
        self.projectiles = advanced;
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("projectile tick overflow"))?;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "projectiles": self.projectiles.len(),
            "next_id": self.next_id,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "projectiles": self.projectiles.iter().map(Projectile::to_json).collect::<Vec<_>>(),
            "next_id": self.next_id,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = read_u64(value, "schema")?;
        if schema != SCHEMA_VERSION {
            return Err(KeystoneError::invalid(format!("unsupported projectile schema: {schema}")));
        }
        let settings = BallisticSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("projectile state needs settings"))?
        )?;
        let entries = value.get("projectiles").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("projectile state needs projectiles"))?;
        if entries.len() > settings.max_projectiles {
            return Err(KeystoneError::invalid("projectile state exceeds capacity"));
        }
        let next_id = read_u32(value, "next_id")?;
        if next_id == 0 {
            return Err(KeystoneError::invalid("projectile next_id must start at 1"));
        }
        let tick = read_u64(value, "tick")?;

        let mut seen = BTreeSet::new();
        let mut projectiles = Vec::with_capacity(entries.len());
        for entry in entries {
            let projectile = Projectile::from_json(entry)?;
            if projectile.id >= next_id {
                return Err(KeystoneError::invalid("projectile id must be below next_id"));
            }
            if !seen.insert(projectile.id) {
                return Err(KeystoneError::invalid("duplicate projectile id"));
            }
            projectiles.push(projectile);
        }
        let mut sorted: Vec<u32> = seen.into_iter().collect();
        sorted.sort_unstable();
        if sorted.iter().enumerate().any(|(index, id)| *id as usize != index + 1) {
            return Err(KeystoneError::invalid("projectile ids must form a contiguous 1-based sequence"));
        }
        Ok(Self { settings, projectiles, tick, next_id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_physics() {
        assert!(BallisticSettings::new(0, -9.81, 0.01, 100.0).is_err());
        assert!(BallisticSettings::new(32, 9.81, 0.01, 100.0).is_err());
        assert!(BallisticSettings::new(32, f64::NAN, 0.01, 100.0).is_err());
        assert!(BallisticSettings::new(32, -9.81, -0.01, 100.0).is_err());
        assert!(BallisticSettings::new(32, -9.81, 1.01, 100.0).is_err());
        assert!(BallisticSettings::new(32, -9.81, f64::NAN, 100.0).is_err());
        assert!(BallisticSettings::new(32, -9.81, 0.01, 0.0).is_err());
        assert!(BallisticSettings::new(32, -9.81, 0.01, f64::INFINITY).is_err());
        let settings = BallisticSettings::new(32, -9.81, 0.01, 100.0).unwrap();
        assert_eq!(settings.report()["max_projectiles"], 32);
        assert_eq!(BallisticSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn spawn_and_step_are_deterministic() {
        let mut first = BallisticRuntime::new(
            BallisticSettings::new(8, -9.81, 0.01, 100.0).unwrap(),
        );
        let mut second = BallisticRuntime::new(
            BallisticSettings::new(8, -9.81, 0.01, 100.0).unwrap(),
        );
        for runtime in [&mut first, &mut second] {
            assert_eq!(runtime.spawn(0.0, 5.0, 0.0, 10.0, 0.0, 0.0).unwrap(), 1);
            assert_eq!(runtime.spawn(1.0, 5.0, 0.0, 0.0, 0.0, 3.0).unwrap(), 2);
            assert!(runtime.spawn(2.0, 5.0, 0.0, 0.0, 0.0, 200.0).is_err());
            assert!(runtime.step(0.0).is_err());
            assert!(runtime.step(10.1).is_err());
            for _ in 0..3 {
                runtime.step(0.1).unwrap();
            }
        }
        assert_eq!(first.report(), second.report());
        assert_eq!(first.report()["tick"], 3);
        assert_eq!(first.report()["projectiles"], 2);
        assert_eq!(first.report()["next_id"], 3);
        assert_eq!(first.to_json(), second.to_json());
        assert!(first.projectiles()[0].y < 5.0);
    }
}
