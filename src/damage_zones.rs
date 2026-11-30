//! Deterministic, CPU-only damage-volume accumulation with replayable state.
//!
//! Zones are spherical and their contribution is summed in id order, so two
//! runtimes given the same operations always produce the same floats,
//! regardless of insertion or iteration order. Accumulated damage is kept in
//! per-entity maps capped by configuration. There is no GPU path and no
//! dependency on any other gameplay runtime.

use std::collections::BTreeMap;

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Accumulator capacity used when a JSON document omits max_accum; the
/// settings wire format normally carries only max_zones and resistance.
const DEFAULT_MAX_ACCUM: usize = 64;

/// One spherical damage volume. dps is damage per second applied while a
/// point is inside the sphere (the boundary is inclusive).
#[derive(Debug, Clone, PartialEq)]
pub struct DamageZone {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub radius: f64,
    pub dps: f64,
}

impl DamageZone {
    /// Validate every field against the zone contract.
    pub fn validate(&self) -> Result<()> {
        if !self.x.is_finite() || !self.y.is_finite() || !self.z.is_finite() {
            return Err(KeystoneError::invalid("zone coordinates must be finite"));
        }
        if !self.radius.is_finite() || self.radius <= 0.0 {
            return Err(KeystoneError::invalid("zone radius must be positive and finite"));
        }
        if !self.dps.is_finite() || self.dps < 0.0 {
            return Err(KeystoneError::invalid("zone dps must be finite and non-negative"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "x": self.x,
            "y": self.y,
            "z": self.z,
            "radius": self.radius,
            "dps": self.dps,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> f64 {
            value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
        };
        let zone = Self {
            id: value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("zone id must be an unsigned integer"))?,
            x: number("x"),
            y: number("y"),
            z: number("z"),
            radius: number("radius"),
            dps: number("dps"),
        };
        zone.validate()?;
        Ok(zone)
    }
}

/// Validated configuration for the damage-zone runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct DamageSettings {
    pub max_zones: usize,
    pub resistance: f64,
    pub max_accum: usize,
}

impl DamageSettings {
    pub fn new(max_zones: usize, resistance: f64, max_accum: usize) -> Result<Self> {
        if max_zones == 0 {
            return Err(KeystoneError::invalid("max_zones must be positive"));
        }
        if max_accum == 0 {
            return Err(KeystoneError::invalid("max_accum must be positive"));
        }
        if !resistance.is_finite() || !(0.0..=1.0).contains(&resistance) {
            return Err(KeystoneError::invalid("resistance must be finite in [0, 1]"));
        }
        Ok(Self { max_zones, resistance, max_accum })
    }

    pub fn to_json(&self) -> Value {
        let mut value = json!({ "max_zones": self.max_zones, "resistance": self.resistance });
        if self.max_accum != DEFAULT_MAX_ACCUM {
            value["max_accum"] = json!(self.max_accum);
        }
        value
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_zones = value.get("max_zones").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("max_zones must be an unsigned integer"))?
            as usize;
        let resistance = value.get("resistance").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("resistance must be a number"))?;
        let max_accum = match value.get("max_accum") {
            Some(value) => value.as_u64()
                .ok_or_else(|| KeystoneError::invalid("max_accum must be an unsigned integer"))?
                as usize,
            None => DEFAULT_MAX_ACCUM,
        };
        Self::new(max_zones, resistance, max_accum)
    }

    pub fn report(&self) -> Value {
        json!({ "max_zones": self.max_zones, "resistance": self.resistance })
    }
}

/// Fixed damage-zone state. Every mutation is a pure function of the current
/// state and its inputs, so replays stay bit-for-bit identical.
pub struct DamageRuntime {
    settings: DamageSettings,
    zones: BTreeMap<u64, DamageZone>,
    accum: BTreeMap<u64, f64>,
    tick: u64,
}

impl DamageRuntime {
    pub fn new(settings: DamageSettings) -> Result<Self> {
        Ok(Self {
            settings,
            zones: BTreeMap::new(),
            accum: BTreeMap::new(),
            tick: 0,
        })
    }

    pub fn settings(&self) -> &DamageSettings { &self.settings }
    pub fn zones(&self) -> &BTreeMap<u64, DamageZone> { &self.zones }
    pub fn accum(&self) -> &BTreeMap<u64, f64> { &self.accum }

    /// Insert a zone, rejecting duplicate ids, invalid fields and overflow.
    pub fn add(&mut self, zone: DamageZone) -> Result<()> {
        if self.zones.contains_key(&zone.id) {
            return Err(KeystoneError::invalid("duplicate zone id"));
        }
        if self.zones.len() >= self.settings.max_zones {
            return Err(KeystoneError::state("damage zone capacity exceeded"));
        }
        zone.validate()?;
        self.zones.insert(zone.id, zone);
        Ok(())
    }

    /// Sum the dps of every zone containing the point, scale by time and
    /// resistance, and add the result to the entity's accumulated damage.
    /// Normalized distances keep the containment test finite even for very
    /// large coordinates.
    pub fn sample(&mut self, entity: u64, x: f64, y: f64, z: f64, dt: f64) -> Result<f64> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err(KeystoneError::invalid("sample coordinates must be finite"));
        }
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("sample dt must be positive and finite"));
        }
        let mut dps = 0.0;
        for zone in self.zones.values() {
            let nx = (x - zone.x) / zone.radius;
            let ny = (y - zone.y) / zone.radius;
            let nz = (z - zone.z) / zone.radius;
            if nx * nx + ny * ny + nz * nz <= 1.0 {
                dps += zone.dps;
                if !dps.is_finite() {
                    return Err(KeystoneError::state("non-finite zone dps sum"));
                }
            }
        }
        let applied = dps * dt * (1.0 - self.settings.resistance);
        if !applied.is_finite() {
            return Err(KeystoneError::state("non-finite applied damage"));
        }
        if !self.accum.contains_key(&entity) && self.accum.len() >= self.settings.max_accum {
            return Err(KeystoneError::state("damage accumulator capacity exceeded"));
        }
        let updated = self.accum.get(&entity).copied().unwrap_or(0.0) + applied;
        if !updated.is_finite() {
            return Err(KeystoneError::state("non-finite entity damage total"));
        }
        self.accum.insert(entity, updated);
        Ok(applied)
    }

    /// Remove all accumulated damage for an entity. Clearing an entity that
    /// has no accumulated damage is a no-op.
    pub fn clear(&mut self, entity: u64) -> Result<()> {
        self.accum.remove(&entity);
        Ok(())
    }

    /// Advance the replay clock by a positive, finite delta.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("damage dt must be positive and finite"));
        }
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("damage tick overflow"))?;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        let damage = self.accum.values().fold(0.0, |total, value| total + value);
        json!({
            "schema": 1,
            "tick": self.tick,
            "zones": self.zones.len(),
            "entities": self.accum.len(),
            "damage": damage,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "zones": self.zones.values().map(DamageZone::to_json).collect::<Vec<_>>(),
            "accum": self.accum.iter()
                .map(|(entity, damage)| json!([entity, damage]))
                .collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Strict restore: require the schema, settings, arrays and tick, then
    /// rebuild through add() so duplicate ids and capacity violations fail.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("damage schema required"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid("unsupported damage schema"));
        }
        let settings = DamageSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("damage settings required"))?,
        )?;
        let zone_entries = value.get("zones").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("damage zones must be an array"))?;
        let accum_entries = value.get("accum").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("damage accum must be an array"))?;
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("damage tick must be an unsigned integer"))?;

        let mut runtime = Self::new(settings)?;
        for entry in zone_entries {
            runtime.add(DamageZone::from_json(entry)?)?;
        }
        for entry in accum_entries {
            let pair = entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("damage accum entry must be [entity, damage]"))?;
            if pair.len() != 2 {
                return Err(KeystoneError::invalid("damage accum entry must be [entity, damage]"));
            }
            let entity = pair[0].as_u64()
                .ok_or_else(|| KeystoneError::invalid("damage accum entity must be an unsigned integer"))?;
            let damage = pair[1].as_f64()
                .ok_or_else(|| KeystoneError::invalid("damage accum damage must be a number"))?;
            if !damage.is_finite() || damage < 0.0 {
                return Err(KeystoneError::invalid("damage accum value must be finite and non-negative"));
            }
            if runtime.accum.contains_key(&entity) {
                return Err(KeystoneError::invalid("duplicate damage accum entity"));
            }
            if runtime.accum.len() >= runtime.settings.max_accum {
                return Err(KeystoneError::state("damage accumulator capacity exceeded"));
            }
            runtime.accum.insert(entity, damage);
        }
        runtime.tick = tick;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_resistance() {
        assert!(DamageSettings::new(16, f64::NAN, 64).is_err());
        assert!(DamageSettings::new(16, f64::INFINITY, 64).is_err());
        assert!(DamageSettings::new(16, -0.01, 64).is_err());
        assert!(DamageSettings::new(16, 1.01, 64).is_err());
        assert!(DamageSettings::new(0, 0.25, 64).is_err());
        assert!(DamageSettings::new(16, 0.25, 0).is_err());
        assert_eq!(DamageSettings::new(16, 0.0, 64).unwrap().resistance, 0.0);
        assert_eq!(DamageSettings::new(16, 1.0, 64).unwrap().resistance, 1.0);
        let settings = DamageSettings::new(16, 0.25, 64).unwrap();
        assert_eq!(DamageSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn accumulation_is_deterministic() {
        let settings = || DamageSettings::new(16, 0.25, 64).unwrap();
        let zone_a = DamageZone {
            id: 1, x: 0.0, y: 0.0, z: 0.0, radius: 5.0, dps: 8.0,
        };
        let zone_b = DamageZone {
            id: 2, x: 2.0, y: 0.0, z: 0.0, radius: 2.0, dps: 4.0,
        };
        let mut first = DamageRuntime::new(settings()).unwrap();
        let mut replay = DamageRuntime::new(settings()).unwrap();
        // Insertion order differs, but dps is summed in id order on both sides.
        first.add(zone_a.clone()).unwrap();
        first.add(zone_b.clone()).unwrap();
        replay.add(zone_b.clone()).unwrap();
        replay.add(zone_a.clone()).unwrap();

        for _ in 0..3 {
            let expected = first.sample(7, 0.0, 0.0, 0.0, 0.25).unwrap();
            assert_eq!(replay.sample(7, 0.0, 0.0, 0.0, 0.25).unwrap(), expected);
            assert_eq!(first.step(0.25).unwrap(), replay.step(0.25).unwrap());
        }
        // Both zones contain the origin: 12 dps * 0.25 * (1 - 0.25) per sample.
        assert!((first.accum()[&7] - 6.75).abs() < 1e-12);
        assert_eq!(first.report(), replay.report());
        assert_eq!(first.report()["tick"], 3);
        assert_eq!(first.report()["entities"], 1);
        assert_eq!(first.to_json(), replay.to_json());

        // A strict JSON round-trip continues identically.
        let mut restored = DamageRuntime::from_json(&first.to_json()).unwrap();
        assert_eq!(restored.to_json(), first.to_json());
        assert_eq!(
            restored.sample(7, 0.0, 0.0, 0.0, 0.5).unwrap(),
            first.sample(7, 0.0, 0.0, 0.0, 0.5).unwrap(),
        );
        assert_eq!(restored.report(), first.report());

        // Invalid input, duplicate ids, capacity and clearing.
        assert!(first.add(DamageZone { id: 1, ..zone_a.clone() }).is_err());
        assert!(first.sample(8, f64::NAN, 0.0, 0.0, 0.25).is_err());
        assert!(first.sample(8, 0.0, 0.0, 0.0, 0.0).is_err());
        assert!(first.step(0.0).is_err());
        let mut tiny = DamageRuntime::new(DamageSettings::new(4, 0.0, 1).unwrap()).unwrap();
        tiny.add(zone_a).unwrap();
        tiny.sample(1, 0.0, 0.0, 0.0, 0.5).unwrap();
        assert!(tiny.sample(2, 0.0, 0.0, 0.0, 0.5).is_err(), "new entity exceeds max_accum");
        tiny.clear(1).unwrap();
        assert!(tiny.accum().is_empty());
        assert_eq!(tiny.report()["damage"], 0.0);
    }
}
