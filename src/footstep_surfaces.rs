//! Deterministic, CPU-only footstep surface classifier with capped replayable steps.
//!
//! A point is classified against axis-aligned surface regions; ties are broken
//! by the lowest region id so two runtimes fed the same regions and steps
//! always produce identical reports and JSON snapshots. There is no GPU path
//! and no dependency on another gameplay runtime.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const SCHEMA_VERSION: u32 = 1;
const MAX_STEPS: usize = 64;

/// Surface category, which selects the applied gain multiplier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Stone,
    Wood,
    Grass,
    Metal,
    Water,
}

impl SurfaceKind {
    /// Stable wire name used by JSON snapshots and reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Stone => "stone",
            Self::Wood => "wood",
            Self::Grass => "grass",
            Self::Metal => "metal",
            Self::Water => "water",
        }
    }

    /// Parse a wire name, rejecting anything unknown.
    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "stone" => Ok(Self::Stone),
            "wood" => Ok(Self::Wood),
            "grass" => Ok(Self::Grass),
            "metal" => Ok(Self::Metal),
            "water" => Ok(Self::Water),
            other => Err(KeystoneError::invalid(format!("unknown surface kind: {other}"))),
        }
    }
}

/// Fixed gain multiplier for each surface kind.
fn surface_multiplier(kind: SurfaceKind) -> f64 {
    match kind {
        SurfaceKind::Stone => 1.0,
        SurfaceKind::Wood => 1.2,
        SurfaceKind::Grass => 0.6,
        SurfaceKind::Metal => 1.5,
        SurfaceKind::Water => 0.8,
    }
}

/// An axis-aligned surface region with a unique id.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceRegion {
    pub id: u32,
    pub kind: SurfaceKind,
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl SurfaceRegion {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind.as_str(),
            "min_x": self.min_x,
            "min_y": self.min_y,
            "max_x": self.max_x,
            "max_y": self.max_y,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = read_u64(value, "id")?;
        let id = u32::try_from(id)
            .map_err(|_| KeystoneError::invalid("surface region id is too large"))?;
        let kind = SurfaceKind::from_str(value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("surface region needs a kind"))?)?;
        let region = Self {
            id,
            kind,
            min_x: read_f64(value, "min_x")?,
            min_y: read_f64(value, "min_y")?,
            max_x: read_f64(value, "max_x")?,
            max_y: read_f64(value, "max_y")?,
        };
        validate_region(&region)?;
        Ok(region)
    }
}

fn validate_region(region: &SurfaceRegion) -> Result<()> {
    if !region.min_x.is_finite() || !region.min_y.is_finite()
        || !region.max_x.is_finite() || !region.max_y.is_finite()
        || region.min_x >= region.max_x || region.min_y >= region.max_y {
        return Err(KeystoneError::invalid(
            "surface region bounds must be finite with positive extents"));
    }
    Ok(())
}

/// Region capacity and the base gain applied to every footstep.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceSettings {
    pub max_regions: usize,
    pub step_gain: f64,
}

impl SurfaceSettings {
    pub fn new(max_regions: usize, step_gain: f64) -> Result<Self> {
        if max_regions == 0 {
            return Err(KeystoneError::invalid("surface capacity must be positive"));
        }
        if !step_gain.is_finite() || step_gain < 0.0 || step_gain > 1.0e12 {
            return Err(KeystoneError::invalid(
                "surface step gain must be finite and non-negative"));
        }
        Ok(Self { max_regions, step_gain })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_regions": self.max_regions, "step_gain": self.step_gain})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(read_usize(value, "max_regions")?, read_f64(value, "step_gain")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable record in the retained footstep stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Footstep {
    pub tick: u64,
    pub kind: SurfaceKind,
    pub gain: f64,
}

impl Footstep {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "kind": self.kind.as_str(), "gain": self.gain})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let gain = read_f64(value, "gain")?;
        if gain < 0.0 {
            return Err(KeystoneError::invalid("footstep gain must be non-negative"));
        }
        let kind = SurfaceKind::from_str(value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("footstep needs a kind"))?)?;
        Ok(Self { tick: read_u64(value, "tick")?, kind, gain })
    }
}

/// Fixed-step footstep classifier. Regions stay sorted by id, and the step
/// history is a FIFO capped at 64 entries.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceRuntime {
    settings: SurfaceSettings,
    regions: Vec<SurfaceRegion>,
    steps: Vec<Footstep>,
    tick: u64,
}

impl SurfaceRuntime {
    pub fn new(settings: SurfaceSettings) -> Self {
        Self { settings, regions: Vec::new(), steps: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &SurfaceSettings { &self.settings }

    pub fn regions(&self) -> &[SurfaceRegion] { &self.regions }

    pub fn steps(&self) -> &[Footstep] { &self.steps }

    /// Add a finite, non-degenerate region with a unique id, keeping the list
    /// sorted by id.
    pub fn add_region(&mut self, region: SurfaceRegion) -> Result<()> {
        validate_region(&region)?;
        if self.regions.iter().any(|existing| existing.id == region.id) {
            return Err(KeystoneError::invalid(format!("duplicate surface region id: {}", region.id)));
        }
        if self.regions.len() >= self.settings.max_regions {
            return Err(KeystoneError::invalid("surface region capacity reached"));
        }
        self.regions.push(region);
        self.regions.sort_by_key(|entry| entry.id);
        Ok(())
    }

    /// Classify a world-space point at the current tick and record the step.
    /// Overlapping regions resolve to the lowest id; outside every region the
    /// surface defaults to stone.
    pub fn step_at(&mut self, x: f64, y: f64) -> Result<Footstep> {
        if !x.is_finite() || !y.is_finite() {
            return Err(KeystoneError::invalid("footstep position must be finite"));
        }
        let kind = self.regions.iter()
            .find(|region| x >= region.min_x && x <= region.max_x
                && y >= region.min_y && y <= region.max_y)
            .map(|region| region.kind)
            .unwrap_or(SurfaceKind::Stone);
        let gain = (self.settings.step_gain * surface_multiplier(kind)).min(1.0e18);
        let footstep = Footstep { tick: self.tick, kind, gain };
        if self.steps.len() >= MAX_STEPS {
            self.steps.remove(0);
        }
        self.steps.push(footstep.clone());
        Ok(footstep)
    }

    /// Advance one tick and return the summary report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("footstep step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "regions": self.regions.len(),
            "steps": self.steps.len(),
            "last_kind": self.steps.last()
                .map_or(SurfaceKind::Stone.as_str(), |step| step.kind.as_str()),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "regions": self.regions.iter().map(SurfaceRegion::to_json).collect::<Vec<_>>(),
            "steps": self.steps.iter().map(Footstep::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("footstep state needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid(format!("unsupported footstep schema: {schema}")));
        }
        let settings = SurfaceSettings::from_json(value.get("settings")
            .ok_or_else(|| KeystoneError::invalid("footstep state needs settings"))?)?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("regions").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_regions {
                return Err(KeystoneError::invalid("footstep regions exceed capacity"));
            }
            for entry in entries {
                runtime.add_region(SurfaceRegion::from_json(entry)?)?;
            }
        }
        if let Some(entries) = value.get("steps").and_then(Value::as_array) {
            if entries.len() > MAX_STEPS {
                return Err(KeystoneError::invalid("footstep history exceeds capacity"));
            }
            for entry in entries {
                runtime.steps.push(Footstep::from_json(entry)?);
            }
        }
        runtime.tick = read_u64(value, "tick")?;
        Ok(runtime)
    }
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("footstep needs a numeric {key}")))
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    usize::try_from(read_u64(value, key)?)
        .map_err(|_| KeystoneError::invalid(format!("footstep {key} is too large")))
}

fn read_f64(value: &Value, key: &str) -> Result<f64> {
    let raw = value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("footstep needs a numeric {key}")))?;
    if !raw.is_finite() {
        return Err(KeystoneError::invalid(format!("footstep {key} must be finite")));
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_gain() {
        assert!(SurfaceSettings::new(0, 1.0).is_err());
        assert!(SurfaceSettings::new(8, -0.1).is_err());
        assert!(SurfaceSettings::new(8, f64::NAN).is_err());
        assert!(SurfaceSettings::new(8, f64::INFINITY).is_err());
        let settings = SurfaceSettings::new(8, 0.0).unwrap();
        assert_eq!(SurfaceSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_regions"], 8);
        assert_eq!(settings.report()["step_gain"], 0.0);
    }

    #[test]
    fn surface_multipliers_are_distinct() {
        let gains = [SurfaceKind::Stone, SurfaceKind::Wood, SurfaceKind::Grass,
            SurfaceKind::Metal, SurfaceKind::Water]
            .map(surface_multiplier);
        assert_eq!(gains, [1.0, 1.2, 0.6, 1.5, 0.8]);
        let mut sorted = gains;
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for pair in sorted.windows(2) {
            assert!(pair[0] < pair[1]);
        }
    }
}
