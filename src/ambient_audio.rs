//! Deterministic ambient audio zone blending (CPU-only, no GPU path).
//!
//! Distinct from reverb zones: an ambient zone is an axis-aligned rectangle
//! with a target volume. The runtime blends the active mix toward the loudest
//! zone containing the listener; the same settings and sample sequence always
//! produce the same mix.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable ambient zone: an axis-aligned rectangle and its target volume.
#[derive(Debug, Clone, PartialEq)]
pub struct AmbientZone {
    pub id: u32,
    pub name: String,
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub volume: f64,
}

impl AmbientZone {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "min_x": self.min_x,
            "min_y": self.min_y,
            "max_x": self.max_x,
            "max_y": self.max_y,
            "volume": self.volume,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> Result<f64> {
            value.get(key).and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("ambient zone coordinates must be numeric"))
        };
        Ok(Self {
            id: value.get("id").and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| KeystoneError::invalid("ambient zone needs a u32 id"))?,
            name: value.get("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("ambient zone needs a name"))?
                .to_string(),
            min_x: number("min_x")?,
            min_y: number("min_y")?,
            max_x: number("max_x")?,
            max_y: number("max_y")?,
            volume: number("volume")?,
        })
    }
}

/// Serializable ambient settings: zone capacity and per-sample blend rate.
#[derive(Debug, Clone, PartialEq)]
pub struct AmbientSettings {
    pub max_zones: usize,
    pub blend: f64,
}

impl AmbientSettings {
    pub fn new(max_zones: usize, blend: f64) -> Result<Self> {
        if max_zones == 0 {
            return Err(KeystoneError::invalid("ambient max_zones must be positive"));
        }
        if !blend.is_finite() || !(0.0..=1.0).contains(&blend) {
            return Err(KeystoneError::invalid("ambient blend must be finite and within [0, 1]"));
        }
        Ok(Self { max_zones, blend })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_zones": self.max_zones, "blend": self.blend})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_zones = value.get("max_zones").and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(0);
        let blend = value.get("blend").and_then(Value::as_f64).unwrap_or(f64::NAN);
        Self::new(max_zones, blend)
    }

    pub fn report(&self) -> Value {
        json!({"max_zones": self.max_zones, "blend": self.blend})
    }
}

/// One deterministic ambient mix decision for a listener sample.
#[derive(Debug, Clone, PartialEq)]
pub struct AmbientMix {
    pub tick: u64,
    pub zone: Option<u32>,
    pub volume: f64,
}

impl AmbientMix {
    fn new() -> Self {
        Self { tick: 0, zone: None, volume: 0.0 }
    }

    fn to_json(&self) -> Value {
        json!({"tick": self.tick, "zone": self.zone, "volume": self.volume})
    }

    fn from_json(value: &Value) -> Result<Self> {
        let volume = value.get("volume").and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(KeystoneError::invalid("ambient mix volume must be within [0, 1]"));
        }
        let zone = match value.get("zone") {
            None | Some(Value::Null) => None,
            Some(entry) => Some(entry.as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| KeystoneError::invalid("ambient mix zone must be a u32 id"))?),
        };
        Ok(Self {
            tick: value.get("tick").and_then(Value::as_u64).unwrap_or(0),
            zone,
            volume,
        })
    }
}

/// Fixed-step runtime holding the sorted zones and the current ambient mix.
pub struct AmbientRuntime {
    settings: AmbientSettings,
    zones: Vec<AmbientZone>,
    mix: AmbientMix,
    tick: u64,
}

impl AmbientRuntime {
    pub fn new(settings: AmbientSettings) -> Result<Self> {
        Ok(Self { settings, zones: Vec::new(), mix: AmbientMix::new(), tick: 0 })
    }

    pub fn settings(&self) -> &AmbientSettings { &self.settings }
    pub fn zones(&self) -> &[AmbientZone] { &self.zones }
    pub fn mix(&self) -> &AmbientMix { &self.mix }

    /// Insert a validated zone, keeping the collection sorted by id.
    pub fn add_zone(&mut self, z: AmbientZone) -> Result<()> {
        if z.name.trim().is_empty() {
            return Err(KeystoneError::invalid("ambient zone name must not be blank"));
        }
        if !z.min_x.is_finite() || !z.min_y.is_finite()
            || !z.max_x.is_finite() || !z.max_y.is_finite()
            || z.min_x >= z.max_x || z.min_y >= z.max_y {
            return Err(KeystoneError::invalid("ambient zone rectangle must be finite and non-degenerate"));
        }
        if !z.volume.is_finite() || !(0.0..=1.0).contains(&z.volume) {
            return Err(KeystoneError::invalid("ambient zone volume must be within [0, 1]"));
        }
        if self.zones.len() >= self.settings.max_zones {
            return Err(KeystoneError::state("ambient zone capacity reached"));
        }
        match self.zones.binary_search_by_key(&z.id, |existing| existing.id) {
            Ok(_) => Err(KeystoneError::invalid("ambient zone id already exists")),
            Err(index) => {
                self.zones.insert(index, z);
                Ok(())
            }
        }
    }

    /// Sample the listener position and advance the blended ambient mix.
    pub fn sample(&mut self, x: f64, y: f64) -> Result<AmbientMix> {
        if !x.is_finite() || !y.is_finite() {
            return Err(KeystoneError::invalid("ambient sample position must be finite"));
        }
        let mut chosen: Option<&AmbientZone> = None;
        for zone in &self.zones {
            if x < zone.min_x || x > zone.max_x || y < zone.min_y || y > zone.max_y {
                continue;
            }
            let better = chosen.map_or(true, |current| {
                zone.volume > current.volume
                    || (zone.volume == current.volume && zone.id < current.id)
            });
            if better {
                chosen = Some(zone);
            }
        }
        let target = chosen.map_or(0.0, |zone| zone.volume);
        let zone = chosen.map(|zone| zone.id);
        let current = self.mix.volume;
        let next = if self.settings.blend == 0.0 {
            target
        } else {
            current + (target - current) * self.settings.blend
        };
        self.mix.volume = next.clamp(0.0, 1.0);
        self.mix.zone = zone;
        self.mix.tick += 1;
        Ok(self.mix.clone())
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("ambient step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "zones": self.zones.iter().map(|zone| zone.to_json()).collect::<Vec<_>>(),
            "mix": self.mix.to_json(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("ambient state needs a schema"))?;
        if schema != 1 { return Err(KeystoneError::invalid("unsupported ambient schema")); }
        let settings = AmbientSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("ambient runtime needs settings"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        if let Some(zones) = value.get("zones").and_then(Value::as_array) {
            for entry in zones {
                runtime.add_zone(AmbientZone::from_json(entry)?)?;
            }
        }
        if let Some(mix) = value.get("mix") {
            runtime.mix = AmbientMix::from_json(mix)?;
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("ambient state needs a tick"))?;
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "zones": self.zones.len(),
            "volume": self.mix.volume,
            "active_zone": self.mix.zone,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_blend() {
        assert!(AmbientSettings::new(0, 0.5).is_err());
        assert!(AmbientSettings::new(16, -0.01).is_err());
        assert!(AmbientSettings::new(16, 1.01).is_err());
        assert!(AmbientSettings::new(16, f64::NAN).is_err());
        assert!(AmbientSettings::new(16, f64::INFINITY).is_err());
        let settings = AmbientSettings::new(16, 0.5).unwrap();
        assert_eq!(AmbientSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_zones"], 16);
        assert_eq!(settings.report()["blend"], 0.5);
    }

    #[test]
    fn sample_selects_loudest() {
        let mut runtime = AmbientRuntime::new(
            AmbientSettings::new(8, 0.0).unwrap(),
        ).unwrap();
        runtime.add_zone(AmbientZone {
            id: 2,
            name: "loud".to_string(),
            min_x: 0.0, min_y: 0.0, max_x: 10.0, max_y: 10.0,
            volume: 0.9,
        }).unwrap();
        runtime.add_zone(AmbientZone {
            id: 1,
            name: "quiet".to_string(),
            min_x: 0.0, min_y: 0.0, max_x: 10.0, max_y: 10.0,
            volume: 0.2,
        }).unwrap();
        assert_eq!(runtime.zones()[0].id, 1);
        assert_eq!(runtime.zones()[1].id, 2);
        let mix = runtime.sample(5.0, 5.0).unwrap();
        assert_eq!(mix.zone, Some(2));
        assert_eq!(mix.volume, 0.9);
        assert_eq!(mix.tick, 1);
        assert_eq!(runtime.mix(), &mix);
        assert_eq!(runtime.sample(50.0, 50.0).unwrap().zone, None);
        assert_eq!(runtime.sample(50.0, 50.0).unwrap().volume, 0.0);
        assert!(runtime.sample(f64::NAN, 0.0).is_err());
        assert!(runtime.step(0.0).is_err());
    }
}
