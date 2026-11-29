//! Deterministic progression/XP runtime (CPU-only).
//!
//! Experience is granted synchronously, level-ups are emitted in a fixed
//! order and tracks are keyed by string id in a BTreeMap, so the same grant
//! stream replays identically on every run. The module is pure in-memory
//! state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// Validated XP curve used when registering progression tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressionSettings {
    pub max_tracks: usize,
    pub base_xp: u64,
    pub xp_growth: u64,
    pub max_level: u32,
    pub points_per_level: u32,
}

impl ProgressionSettings {
    pub fn new(
        max_tracks: usize, base_xp: u64, xp_growth: u64, max_level: u32,
        points_per_level: u32,
    ) -> Result<Self> {
        if max_tracks == 0 || base_xp == 0 || xp_growth == 0
            || max_level == 0 || points_per_level == 0 {
            return Err(KeystoneError::invalid(
                "progression needs positive max_tracks, base_xp, xp_growth, \
                 max_level and points_per_level"));
        }
        Ok(Self { max_tracks, base_xp, xp_growth, max_level, points_per_level })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_tracks": self.max_tracks,
            "base_xp": self.base_xp,
            "xp_growth": self.xp_growth,
            "max_level": self.max_level,
            "points_per_level": self.points_per_level,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("progression settings need integer {key}")));
        let max_tracks = usize::try_from(integer("max_tracks")?)
            .map_err(|_| KeystoneError::invalid("progression max_tracks is out of range"))?;
        let max_level = u32::try_from(integer("max_level")?)
            .map_err(|_| KeystoneError::invalid("progression max_level is out of range"))?;
        let points_per_level = u32::try_from(integer("points_per_level")?)
            .map_err(|_| KeystoneError::invalid("progression points_per_level is out of range"))?;
        Self::new(
            max_tracks, integer("base_xp")?, integer("xp_growth")?,
            max_level, points_per_level,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "max_tracks": self.max_tracks,
            "base_xp": self.base_xp,
            "xp_growth": self.xp_growth,
            "max_level": self.max_level,
            "points_per_level": self.points_per_level,
        })
    }
}

/// Mutable progression state for one track. New tracks start at level 1.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressionTrack {
    pub id: String,
    pub level: u32,
    pub xp: u64,
    pub spent_points: u32,
    pub attributes: BTreeMap<String, u32>,
}

impl ProgressionTrack {
    fn new(id: String) -> Self {
        Self {
            id,
            level: 1,
            xp: 0,
            spent_points: 0,
            attributes: BTreeMap::new(),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "level": self.level,
            "xp": self.xp,
            "spent_points": self.spent_points,
            "attributes": self.attributes,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("progression track needs integer {key}")));
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("progression track needs an id"))?;
        if id.trim().is_empty() {
            return Err(KeystoneError::invalid("progression track id must be non-blank"));
        }
        let level = u32::try_from(integer("level")?)
            .map_err(|_| KeystoneError::invalid("progression track level is out of range"))?;
        if level == 0 {
            return Err(KeystoneError::invalid("progression track level must be at least 1"));
        }
        let spent_points = u32::try_from(integer("spent_points")?)
            .map_err(|_| KeystoneError::invalid("progression spent_points is out of range"))?;
        let attributes = value.get("attributes").and_then(Value::as_object)
            .ok_or_else(|| KeystoneError::invalid("progression track needs attributes"))?
            .iter()
            .map(|(name, amount)| {
                let amount = amount.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("attribute value must be an integer"))?;
                let amount = u32::try_from(amount)
                    .map_err(|_| KeystoneError::invalid("attribute value is out of range"))?;
                Ok((name.clone(), amount))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        Ok(Self {
            id: id.to_string(),
            level,
            xp: integer("xp")?,
            spent_points,
            attributes,
        })
    }
}

/// One deterministic level-up, recorded at the tick when XP was granted.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressionEvent {
    pub tick: u64,
    pub track: String,
    pub from_level: u32,
    pub to_level: u32,
    pub points: u32,
}

impl ProgressionEvent {
    fn to_json(&self) -> Value {
        json!({
            "tick": self.tick,
            "track": self.track,
            "from_level": self.from_level,
            "to_level": self.to_level,
            "points": self.points,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| value.get(key).and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid(
                format!("progression event needs integer {key}")));
        let small = |key: &str| {
            u32::try_from(integer(key)?)
                .map_err(|_| KeystoneError::invalid(
                    format!("progression event {key} is out of range")))
        };
        let track = value.get("track").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("progression event needs a track"))?;
        if track.trim().is_empty() {
            return Err(KeystoneError::invalid("progression event track must be non-blank"));
        }
        Ok(Self {
            tick: integer("tick")?,
            track: track.to_string(),
            from_level: small("from_level")?,
            to_level: small("to_level")?,
            points: small("points")?,
        })
    }
}

/// XP threshold curve shared by the runtime and callers.
///
/// Level 1 needs no XP. Growth > 1 uses the checked geometric sum
/// base * (growth^(level-1) - 1) / (growth - 1); growth == 1 is linear.
fn threshold_for(settings: &ProgressionSettings, level: u32) -> Result<u64> {
    if level == 0 {
        return Err(KeystoneError::invalid("progression level must be at least 1"));
    }
    if level == 1 {
        return Ok(0);
    }
    if settings.xp_growth > 1 {
        let growth = settings.xp_growth;
        let power = growth.checked_pow(level - 1)
            .ok_or_else(|| KeystoneError::invalid("progression threshold overflow"))?;
        let numerator = power - 1;
        let total = numerator.checked_mul(settings.base_xp)
            .ok_or_else(|| KeystoneError::invalid("progression threshold overflow"))?;
        Ok(total / (growth - 1))
    } else {
        settings.base_xp.checked_mul(u64::from(level - 1))
            .ok_or_else(|| KeystoneError::invalid("progression threshold overflow"))
    }
}

/// Fixed-order progression runtime with replayable XP and level-up events.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressionRuntime {
    settings: ProgressionSettings,
    tracks: BTreeMap<String, ProgressionTrack>,
    events: Vec<ProgressionEvent>,
    tick: u64,
}

impl ProgressionRuntime {
    pub fn new(settings: ProgressionSettings) -> Self {
        Self { settings, tracks: BTreeMap::new(), events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &ProgressionSettings { &self.settings }
    pub fn tracks(&self) -> &BTreeMap<String, ProgressionTrack> { &self.tracks }
    pub fn events(&self) -> &[ProgressionEvent] { &self.events }

    /// Register a new level-1 track. Blank ids, duplicates and tracks beyond
    /// max_tracks are rejected without touching state.
    pub fn create(&mut self, id: String) -> Result<()> {
        if id.trim().is_empty() {
            return Err(KeystoneError::invalid("progression track id must be non-blank"));
        }
        if self.tracks.contains_key(&id) {
            return Err(KeystoneError::invalid(
                format!("progression track {id} already exists")));
        }
        if self.tracks.len() >= self.settings.max_tracks {
            return Err(KeystoneError::state("progression track capacity reached"));
        }
        self.tracks.insert(id.clone(), ProgressionTrack::new(id));
        Ok(())
    }

    /// XP required to enter a level (level 1 is free).
    pub fn threshold(&self, level: u32) -> Result<u64> {
        threshold_for(&self.settings, level)
    }

    /// Unspent points earned by reaching the current level.
    pub fn available_points(
        track: &ProgressionTrack, settings: &ProgressionSettings,
    ) -> u32 {
        track.level.saturating_sub(1).saturating_mul(settings.points_per_level)
            .saturating_sub(track.spent_points)
    }

    /// Add XP and emit one event per crossed threshold, in ascending level
    /// order. The runtime tick is unchanged: XP is granted synchronously.
    pub fn grant_xp(&mut self, id: &str, amount: u64) -> Result<()> {
        let max_level = self.settings.max_level;
        let points = self.settings.points_per_level;
        let tick = self.tick;
        let track = self.tracks.get_mut(id)
            .ok_or_else(|| KeystoneError::invalid(
                format!("progression track {id} does not exist")))?;
        track.xp = track.xp.checked_add(amount)
            .ok_or_else(|| KeystoneError::invalid("progression xp overflow"))?;
        while track.level < max_level {
            let next = track.level + 1;
            if track.xp < threshold_for(&self.settings, next)? {
                break;
            }
            let from = track.level;
            track.level = next;
            self.events.push(ProgressionEvent {
                tick,
                track: id.to_string(),
                from_level: from,
                to_level: next,
                points,
            });
        }
        Ok(())
    }

    /// Spend one available point on an attribute.
    pub fn spend_point(&mut self, id: &str, attribute: &str) -> Result<()> {
        let track = self.tracks.get_mut(id)
            .ok_or_else(|| KeystoneError::invalid(
                format!("progression track {id} does not exist")))?;
        if attribute.trim().is_empty() {
            return Err(KeystoneError::invalid("progression attribute must be non-blank"));
        }
        if Self::available_points(track, &self.settings) == 0 {
            return Err(KeystoneError::state("no available progression points"));
        }
        let attribute = attribute.to_string();
        let value = track.attributes.get(&attribute).copied().unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| KeystoneError::invalid("progression attribute value overflow"))?;
        track.attributes.insert(attribute, value);
        track.spent_points = track.spent_points.checked_add(1)
            .ok_or_else(|| KeystoneError::invalid("progression spent_points overflow"))?;
        Ok(())
    }

    /// Advance one deterministic fixed step and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("progression step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "tracks": self.tracks.len(),
            "events": self.events.len(),
            "max_level": self.settings.max_level,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "tracks": self.tracks.values().map(ProgressionTrack::to_json)
                .collect::<Vec<_>>(),
            "events": self.events.iter().map(ProgressionEvent::to_json)
                .collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim (track order, events and tick intact).
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("progression snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported progression snapshot schema"));
        }
        let settings = ProgressionSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("progression snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);
        for entry in value.get("tracks").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("progression snapshot needs tracks"))? {
            let track = ProgressionTrack::from_json(entry)?;
            if runtime.tracks.contains_key(&track.id) {
                return Err(KeystoneError::invalid("duplicate progression track in snapshot"));
            }
            runtime.tracks.insert(track.id.clone(), track);
        }
        if runtime.tracks.len() > runtime.settings.max_tracks {
            return Err(KeystoneError::invalid("progression snapshot exceeds max_tracks"));
        }
        runtime.events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("progression snapshot needs events"))?
            .iter().map(ProgressionEvent::from_json).collect::<Result<Vec<_>>>()?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("progression snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_invalid_growth() {
        assert!(ProgressionSettings::new(16, 100, 0, 50, 1).is_err());
        assert!(ProgressionSettings::new(0, 100, 2, 50, 1).is_err());
        assert!(ProgressionSettings::new(16, 0, 2, 50, 1).is_err());
        assert!(ProgressionSettings::new(16, 100, 2, 0, 1).is_err());
        assert!(ProgressionSettings::new(16, 100, 2, 50, 0).is_err());
        let settings = ProgressionSettings::new(16, 100, 2, 50, 1).unwrap();
        assert_eq!(ProgressionSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["base_xp"], 100);
        assert_eq!(settings.report()["max_level"], 50);
    }

    #[test]
    fn spend_requires_points() {
        let settings = ProgressionSettings::new(4, 100, 2, 10, 2).unwrap();
        let mut runtime = ProgressionRuntime::new(settings);
        runtime.create("hero".to_string()).unwrap();
        assert!(runtime.spend_point("hero", "vitality").is_err());
        assert!(runtime.spend_point("ghost", "vitality").is_err());
        runtime.grant_xp("hero", 100).unwrap();
        runtime.spend_point("hero", "vitality").unwrap();
        runtime.spend_point("hero", "strength").unwrap();
        assert_eq!(ProgressionRuntime::available_points(
            &runtime.tracks()["hero"], runtime.settings()), 0);
        assert!(runtime.spend_point("hero", "vitality").is_err());
        assert!(runtime.spend_point("hero", " ").is_err());
        assert_eq!(runtime.tracks()["hero"].attributes["vitality"], 1);
    }
}
