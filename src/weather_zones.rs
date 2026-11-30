//! Deterministic, CPU-only weather-zone blending with replayable state.
//!
//! Overlapping zones are arbitrated by lowest id, so a replay always picks the
//! same winner without any dependence on insertion order or iteration order.

use std::collections::BTreeMap;

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// A spherical weather zone. Coordinates are world-space; rain and wind are
/// normalized weights in [0, 1].
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherZone {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub radius: f64,
    pub rain: f64,
    pub wind: f64,
}

impl WeatherZone {
    /// Validate every field against the zone contract.
    pub fn validate(&self) -> Result<()> {
        if !self.x.is_finite() || !self.y.is_finite() || !self.z.is_finite() {
            return Err(KeystoneError::invalid("zone coordinates must be finite"));
        }
        if !self.radius.is_finite() || self.radius <= 0.0 {
            return Err(KeystoneError::invalid("zone radius must be positive and finite"));
        }
        if !self.rain.is_finite() || !(0.0..=1.0).contains(&self.rain)
            || !self.wind.is_finite() || !(0.0..=1.0).contains(&self.wind)
        {
            return Err(KeystoneError::invalid("zone rain/wind must be finite in [0, 1]"));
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
            "rain": self.rain,
            "wind": self.wind,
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
            rain: number("rain"),
            wind: number("wind"),
        };
        zone.validate()?;
        Ok(zone)
    }
}

/// Serializable configuration for the weather-zone runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSettings {
    pub max_zones: usize,
    pub blend: f64,
}

impl WeatherSettings {
    pub fn new(max_zones: usize, blend: f64) -> Result<Self> {
        if max_zones == 0 {
            return Err(KeystoneError::invalid("max_zones must be positive"));
        }
        if !blend.is_finite() || !(0.0..=1.0).contains(&blend) {
            return Err(KeystoneError::invalid("blend must be finite in [0, 1]"));
        }
        Ok(Self { max_zones, blend })
    }

    pub fn to_json(&self) -> Value {
        json!({ "max_zones": self.max_zones, "blend": self.blend })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_zones = value.get("max_zones").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("max_zones must be an unsigned integer"))?
            as usize;
        let blend = value.get("blend").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("blend must be a number"))?;
        Self::new(max_zones, blend)
    }

    pub fn report(&self) -> Value {
        json!({ "max_zones": self.max_zones, "blend": self.blend })
    }
}

/// Fixed weather-zone state. Every mutation is a pure function of the current
/// state and its inputs, so two runtimes given the same operations stay equal.
pub struct WeatherRuntime {
    settings: WeatherSettings,
    zones: BTreeMap<u64, WeatherZone>,
    rain: f64,
    wind: f64,
    tick: u64,
}

impl WeatherRuntime {
    pub fn new(settings: WeatherSettings) -> Result<Self> {
        Ok(Self { settings, zones: BTreeMap::new(), rain: 0.0, wind: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &WeatherSettings { &self.settings }
    pub fn zones(&self) -> &BTreeMap<u64, WeatherZone> { &self.zones }
    pub fn rain(&self) -> f64 { self.rain }
    pub fn wind(&self) -> f64 { self.wind }

    /// Insert a zone, rejecting duplicate ids, invalid fields and overflow.
    pub fn add(&mut self, zone: WeatherZone) -> Result<()> {
        if self.zones.contains_key(&zone.id) {
            return Err(KeystoneError::invalid("duplicate zone id"));
        }
        if self.zones.len() >= self.settings.max_zones {
            return Err(KeystoneError::state("weather zone capacity exceeded"));
        }
        zone.validate()?;
        self.zones.insert(zone.id, zone);
        Ok(())
    }

    /// Blend the current weather toward the lowest-id zone containing the
    /// point, or toward zero when no zone contains it.
    pub fn sample(&mut self, x: f64, y: f64, z: f64) -> Result<()> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err(KeystoneError::invalid("sample coordinates must be finite"));
        }
        let mut winner: Option<&WeatherZone> = None;
        for zone in self.zones.values() {
            let dx = x - zone.x;
            let dy = y - zone.y;
            let dz = z - zone.z;
            let nx = dx / zone.radius;
            let ny = dy / zone.radius;
            let nz = dz / zone.radius;
            if nx * nx + ny * ny + nz * nz <= 1.0
                && winner.map_or(true, |current| zone.id < current.id)
            {
                winner = Some(zone);
            }
        }
        let target_rain = winner.map_or(0.0, |zone| zone.rain);
        let target_wind = winner.map_or(0.0, |zone| zone.wind);
        let blend = self.settings.blend;
        self.rain = (self.rain + (target_rain - self.rain) * blend).max(0.0).min(1.0);
        self.wind = (self.wind + (target_wind - self.wind) * blend).max(0.0).min(1.0);
        if !self.rain.is_finite() || !self.wind.is_finite() {
            return Err(KeystoneError::state("non-finite blended weather value"));
        }
        Ok(())
    }

    /// Advance the replay clock by a positive, finite delta.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("weather dt must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "zones": self.zones.values().map(WeatherZone::to_json).collect::<Vec<_>>(),
            "rain": self.rain,
            "wind": self.wind,
            "tick": self.tick,
        })
    }

    /// Strict restore: require the schema, every field and a zones array, then
    /// re-validate each zone through add() (duplicate ids and bad values fail).
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("weather schema required"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid("unsupported weather schema"));
        }
        let settings = WeatherSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("weather settings required"))?,
        )?;
        let entries = value.get("zones").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("weather zones must be an array"))?;
        let rain = value.get("rain").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("rain must be a number"))?;
        let wind = value.get("wind").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("wind must be a number"))?;
        if !rain.is_finite() || !(0.0..=1.0).contains(&rain)
            || !wind.is_finite() || !(0.0..=1.0).contains(&wind)
        {
            return Err(KeystoneError::invalid("rain/wind must be finite in [0, 1]"));
        }
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("tick must be an unsigned integer"))?;
        let mut runtime = Self::new(settings)?;
        for entry in entries {
            runtime.add(WeatherZone::from_json(entry)?)?;
        }
        runtime.rain = rain;
        runtime.wind = wind;
        runtime.tick = tick;
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "zones": self.zones.len(),
            "rain": self.rain,
            "wind": self.wind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_blend() {
        assert!(WeatherSettings::new(16, f64::NAN).is_err());
        assert!(WeatherSettings::new(16, f64::INFINITY).is_err());
        assert!(WeatherSettings::new(16, -0.01).is_err());
        assert!(WeatherSettings::new(16, 1.01).is_err());
        assert!(WeatherSettings::new(0, 0.5).is_err());
        assert_eq!(WeatherSettings::new(16, 0.0).unwrap().blend, 0.0);
        assert_eq!(WeatherSettings::new(16, 1.0).unwrap().blend, 1.0);
    }

    #[test]
    fn nearest_zone_wins() {
        // blend = 1 makes each sample land exactly on its target.
        let mut runtime = WeatherRuntime::new(WeatherSettings::new(16, 1.0).unwrap()).unwrap();
        runtime.add(WeatherZone {
            id: 9, x: 0.0, y: 0.0, z: 0.0, radius: 1.0, rain: 0.8, wind: 0.7,
        }).unwrap();
        runtime.add(WeatherZone {
            id: 2, x: 0.0, y: 0.0, z: 0.0, radius: 10.0, rain: 0.2, wind: 0.3,
        }).unwrap();

        // Both zones contain the point; the lower id (2) wins deterministically.
        runtime.sample(0.0, 0.0, 0.0).unwrap();
        assert_eq!(runtime.rain(), 0.2);
        assert_eq!(runtime.wind(), 0.3);

        // The boundary is inclusive (distance squared == radius squared).
        runtime.sample(10.0, 0.0, 0.0).unwrap();
        assert_eq!(runtime.rain(), 0.2);

        // Outside every zone the target is zero, even for a distant low id.
        runtime.sample(50.0, 0.0, 0.0).unwrap();
        assert_eq!(runtime.rain(), 0.0);
        assert_eq!(runtime.wind(), 0.0);
        runtime.add(WeatherZone {
            id: 1, x: 0.0, y: 0.0, z: 0.0, radius: 1.0, rain: 0.9, wind: 0.9,
        }).unwrap();
        runtime.sample(50.0, 0.0, 0.0).unwrap();
        assert_eq!(runtime.rain(), 0.0);
    }
}
