//! Deterministic, CPU-only patrol path progress with replayable state.
//!
//! Each active id walks an ordered loop of waypoints at a fixed speed, waits
//! on arrival, and wraps from the last waypoint back to the first. Settings,
//! paths, states and reports are plain JSON values, so a snapshot replays
//! bit-for-bit. Every mutation validates before touching state; there is no
//! GPU path and no clock or wall-time dependency.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

fn f64_field(value: &Value, key: &str, label: &str) -> Result<f64> {
    value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("{label} needs {key}")))
}

fn usize_field(value: &Value, key: &str, label: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("{label} needs {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("{label} {key} is too large")))
}

fn id_field(value: &Value, key: &str, label: &str) -> Result<u32> {
    value.get(key).and_then(Value::as_u64)
        .filter(|n| *n <= u32::MAX as u64)
        .map(|n| n as u32)
        .ok_or_else(|| KeystoneError::invalid(format!("{label} needs a valid {key}")))
}

/// One waypoint: a 3D position and the dwell time applied on arrival.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatrolPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub wait: f64,
}

impl PatrolPoint {
    fn valid(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
            && self.wait.is_finite() && self.wait >= 0.0
    }

    pub fn to_json(&self) -> Value {
        json!({"x": self.x, "y": self.y, "z": self.z, "wait": self.wait})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let point = Self {
            x: f64_field(value, "x", "patrol point")?,
            y: f64_field(value, "y", "patrol point")?,
            z: f64_field(value, "z", "patrol point")?,
            wait: f64_field(value, "wait", "patrol point")?,
        };
        if !point.valid() {
            return Err(KeystoneError::invalid(
                "patrol point needs finite coordinates and a non-negative wait"));
        }
        Ok(point)
    }
}

/// Validated patrol configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct PatrolSettings {
    pub max_paths: usize,
    pub max_points: usize,
    pub speed: f64,
}

impl PatrolSettings {
    pub fn new(max_paths: usize, max_points: usize, speed: f64) -> Result<Self> {
        if max_paths == 0 || max_points == 0 {
            return Err(KeystoneError::invalid("patrol capacities must be positive"));
        }
        if !speed.is_finite() || speed <= 0.0 {
            return Err(KeystoneError::invalid("patrol speed must be finite and positive"));
        }
        Ok(Self { max_paths, max_points, speed })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_paths": self.max_paths,
            "max_points": self.max_points,
            "speed": self.speed,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_paths = usize_field(value, "max_paths", "patrol settings")?;
        // Older snapshots carry only max_paths and speed; keep them replayable.
        let max_points = match value.get("max_points") {
            Some(_) => usize_field(value, "max_points", "patrol settings")?,
            None => 8,
        };
        let speed = f64_field(value, "speed", "patrol settings")?;
        Self::new(max_paths, max_points, speed)
    }

    pub fn report(&self) -> Value {
        json!({"max_paths": self.max_paths, "speed": self.speed})
    }
}

/// Cursor of one active patrol id: progress is the fraction travelled from
/// the current point index towards the next (wrapped) point, and waiting is
/// the remaining dwell time.
#[derive(Debug, Clone, PartialEq)]
pub struct PatrolState {
    pub id: u32,
    pub index: usize,
    pub progress: f64,
    pub waiting: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl PatrolState {
    fn at(id: u32, point: PatrolPoint) -> Self {
        Self {
            id,
            index: 0,
            progress: 0.0,
            waiting: point.wait,
            x: point.x,
            y: point.y,
            z: point.z,
        }
    }

    fn valid(&self, path_len: usize) -> bool {
        self.index < path_len
            && self.progress.is_finite() && (0.0..=1.0).contains(&self.progress)
            && self.waiting.is_finite() && self.waiting >= 0.0
            && self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "index": self.index, "progress": self.progress,
            "waiting": self.waiting, "x": self.x, "y": self.y, "z": self.z,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            id: id_field(value, "id", "patrol state")?,
            index: usize_field(value, "index", "patrol state")?,
            progress: f64_field(value, "progress", "patrol state")?,
            waiting: f64_field(value, "waiting", "patrol state")?,
            x: f64_field(value, "x", "patrol state")?,
            y: f64_field(value, "y", "patrol state")?,
            z: f64_field(value, "z", "patrol state")?,
        })
    }
}

/// In-memory patrol world. Iteration and reporting follow u32 id order.
pub struct PatrolRuntime {
    settings: PatrolSettings,
    paths: BTreeMap<u32, Vec<PatrolPoint>>,
    states: BTreeMap<u32, PatrolState>,
    tick: u64,
}

impl PatrolRuntime {
    pub fn new(settings: PatrolSettings) -> Self {
        Self { settings, paths: BTreeMap::new(), states: BTreeMap::new(), tick: 0 }
    }

    pub fn settings(&self) -> &PatrolSettings { &self.settings }
    pub fn paths(&self) -> &BTreeMap<u32, Vec<PatrolPoint>> { &self.paths }
    pub fn states(&self) -> &BTreeMap<u32, PatrolState> { &self.states }
    pub fn tick(&self) -> u64 { self.tick }

    /// Store a validated closed loop of at least two waypoints under the id.
    pub fn add_path(&mut self, id: u32, points: Vec<PatrolPoint>) -> Result<()> {
        if points.len() < 2 {
            return Err(KeystoneError::invalid("patrol path needs at least two points"));
        }
        if points.len() > self.settings.max_points {
            return Err(KeystoneError::invalid("patrol path point capacity exceeded"));
        }
        if points.iter().any(|point| !point.valid()) {
            return Err(KeystoneError::invalid(
                "patrol points need finite coordinates and a non-negative wait"));
        }
        if !self.paths.contains_key(&id) && self.paths.len() >= self.settings.max_paths {
            return Err(KeystoneError::invalid("patrol path capacity exceeded"));
        }
        self.paths.insert(id, points);
        Ok(())
    }

    /// Place a new state at the first waypoint of a known path.
    pub fn start(&mut self, id: u32) -> Result<()> {
        let first = self.paths.get(&id).and_then(|path| path.first())
            .ok_or_else(|| KeystoneError::invalid(format!("unknown patrol path: {id}")))?;
        self.states.insert(id, PatrolState::at(id, *first));
        Ok(())
    }

    /// Remove a state, reporting whether one was active.
    pub fn stop(&mut self, id: u32) -> Result<bool> {
        Ok(self.states.remove(&id).is_some())
    }

    /// Advance every active id in id order by one fixed step.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("patrol step needs a positive finite dt"));
        }
        let ids: Vec<u32> = self.states.keys().copied().collect();
        for id in ids {
            let path = self.paths.get(&id)
                .ok_or_else(|| KeystoneError::state(format!("patrol state has no path: {id}")))?;
            let state = self.states.get_mut(&id)
                .ok_or_else(|| KeystoneError::state(format!("patrol state disappeared: {id}")))?;

            if state.waiting > 0.0 {
                state.waiting = (state.waiting - dt).max(0.0);
                continue;
            }

            let next_index = (state.index + 1) % path.len();
            let from = path[state.index];
            let to = path[next_index];
            let dx = to.x - from.x;
            let dy = to.y - from.y;
            let dz = to.z - from.z;
            let length = (dx * dx + dy * dy + dz * dz).sqrt();
            let advance = self.settings.speed * dt;
            if length <= 0.0 || state.progress + advance / length >= 1.0 {
                state.index = next_index;
                state.progress = 0.0;
                state.waiting = to.wait;
                state.x = to.x;
                state.y = to.y;
                state.z = to.z;
            } else {
                state.progress += advance / length;
                state.x = from.x + dx * state.progress;
                state.y = from.y + dy * state.progress;
                state.z = from.z + dz * state.progress;
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "paths": self.paths.len(),
            "active": self.states.len(),
            "positions": self.states.values().map(PatrolState::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn to_json(&self) -> Value {
        let mut paths = Map::new();
        for (id, points) in &self.paths {
            paths.insert(id.to_string(),
                json!(points.iter().map(PatrolPoint::to_json).collect::<Vec<_>>()));
        }
        let mut states = Map::new();
        for (id, state) in &self.states {
            states.insert(id.to_string(), state.to_json());
        }
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "paths": paths,
            "states": states,
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim, validating every restored entry.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("patrol snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid(format!("unsupported patrol schema: {schema}")));
        }
        let settings = PatrolSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("patrol snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let paths = value.get("paths").and_then(Value::as_object)
            .ok_or_else(|| KeystoneError::invalid("patrol paths must be an object"))?;
        for (key, entry) in paths {
            let id: u32 = key.parse()
                .map_err(|_| KeystoneError::invalid(format!("invalid patrol path id: {key}")))?;
            let points = entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("patrol path must be an array"))?
                .iter().map(PatrolPoint::from_json).collect::<Result<Vec<_>>>()?;
            runtime.add_path(id, points)?;
        }

        let states = value.get("states").and_then(Value::as_object)
            .ok_or_else(|| KeystoneError::invalid("patrol states must be an object"))?;
        for (key, entry) in states {
            let id: u32 = key.parse()
                .map_err(|_| KeystoneError::invalid(format!("invalid patrol state id: {key}")))?;
            let state = PatrolState::from_json(entry)?;
            if state.id != id {
                return Err(KeystoneError::invalid("patrol state id does not match its key"));
            }
            let len = runtime.paths.get(&id).map(Vec::len)
                .ok_or_else(|| KeystoneError::invalid(format!("patrol state has no path: {id}")))?;
            if !state.valid(len) {
                return Err(KeystoneError::invalid(format!("invalid patrol state: {id}")));
            }
            runtime.states.insert(id, state);
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("patrol snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_speed() {
        assert!(PatrolSettings::new(4, 8, 0.0).is_err());
        assert!(PatrolSettings::new(4, 8, -1.0).is_err());
        assert!(PatrolSettings::new(4, 8, f64::NAN).is_err());
        assert!(PatrolSettings::new(4, 8, f64::INFINITY).is_err());
        assert!(PatrolSettings::new(0, 8, 1.0).is_err());
        assert!(PatrolSettings::new(4, 0, 1.0).is_err());
        assert_eq!(PatrolSettings::from_json(
            &PatrolSettings::new(4, 8, 1.0).unwrap().to_json()).unwrap(),
            PatrolSettings::new(4, 8, 1.0).unwrap());
    }

    #[test]
    fn patrol_wraps() {
        let mut runtime = PatrolRuntime::new(PatrolSettings::new(2, 4, 1.0).unwrap());
        runtime.add_path(7, vec![
            PatrolPoint { x: 0.0, y: 0.0, z: 0.0, wait: 0.0 },
            PatrolPoint { x: 1.0, y: 0.0, z: 0.0, wait: 0.5 },
        ]).unwrap();
        runtime.start(7).unwrap();
        assert!(!runtime.stop(99).unwrap());
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.states()[&7].index, 1);
        assert_eq!(runtime.states()[&7].waiting, 0.5);
        runtime.step(0.5).unwrap();
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.states()[&7].index, 0);
        assert_eq!(runtime.report()["tick"], 3);
        let replay = PatrolRuntime::from_json(&runtime.to_json()).unwrap();
        assert_eq!(replay.to_json(), runtime.to_json());
    }
}
