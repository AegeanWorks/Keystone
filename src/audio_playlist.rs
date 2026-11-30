//! Deterministic, CPU-only audio playlist scheduler with replayable state.
//!
//! Tracks advance by elapsed playback time in fixed steps. All ordering is
//! explicit and the only source of variation is a seeded LCG stored in the
//! snapshot, so two runtimes fed the same operations produce identical
//! reports, events and JSON state. No device and no GPU path are involved.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;

/// How the scheduler selects the next track after one finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    Sequential,
    Loop,
    Shuffle,
}

impl PlayMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sequential => "sequential",
            Self::Loop => "loop",
            Self::Shuffle => "shuffle",
        }
    }

    pub fn from_str(text: &str) -> Result<Self> {
        match text {
            "sequential" => Ok(Self::Sequential),
            "loop" => Ok(Self::Loop),
            "shuffle" => Ok(Self::Shuffle),
            _ => Err(KeystoneError::invalid(format!("unknown play mode: {text}"))),
        }
    }
}

/// One immutable queued track.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: u32,
    pub name: String,
    pub duration: f64,
}

impl Track {
    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(KeystoneError::invalid("playlist track needs a non-blank name"));
        }
        if !self.duration.is_finite() || self.duration <= 0.0 {
            return Err(KeystoneError::invalid("playlist track duration must be positive and finite"));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "duration": self.duration})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .filter(|raw| *raw <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("playlist track needs a u32 id"))? as u32;
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("playlist track needs a name"))?.to_string();
        let duration = value.get("duration").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("playlist track needs a duration"))?;
        let track = Self { id, name, duration };
        track.validate()?;
        Ok(track)
    }
}

/// Serializable playlist limits, playback mode and shuffle seed.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistSettings {
    pub max_tracks: usize,
    pub mode: PlayMode,
    pub seed: u64,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("playlist settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("playlist {key} is too large")))
}

impl PlaylistSettings {
    pub fn new(max_tracks: usize, mode: PlayMode, seed: u64) -> Result<Self> {
        if max_tracks == 0 {
            return Err(KeystoneError::invalid("playlist capacity must be positive"));
        }
        Ok(Self { max_tracks, mode, seed })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_tracks": self.max_tracks,
            "mode": self.mode.as_str(),
            "seed": self.seed,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_tracks = usize_field(value, "max_tracks")?;
        let mode_text = value.get("mode").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("playlist settings need a mode"))?;
        let mode = PlayMode::from_str(mode_text)?;
        // The seed is optional for hand-written settings; snapshots always
        // carry it so a full round trip preserves it exactly.
        let seed = value.get("seed").and_then(Value::as_u64).unwrap_or(0);
        Self::new(max_tracks, mode, seed)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable record in the retained playlist event stream.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayEvent {
    pub tick: u64,
    pub track: u32,
    pub name: String,
    pub kind: String,
}

impl PlayEvent {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "track": self.track, "name": self.name, "kind": self.kind})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("playlist event needs a tick"))?;
        let track = value.get("track").and_then(Value::as_u64)
            .filter(|raw| *raw <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("playlist event needs a u32 track"))? as u32;
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("playlist event needs a name"))?.to_string();
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("playlist event needs a kind"))?.to_string();
        Ok(Self { tick, track, name, kind })
    }
}

/// Fixed-step playlist state. Randomness is a stored LCG, never wall-clock or
/// device state, so replaying a snapshot resumes the exact same sequence.
pub struct PlaylistRuntime {
    settings: PlaylistSettings,
    tracks: Vec<Track>,
    index: usize,
    elapsed: f64,
    events: Vec<PlayEvent>,
    state: u64,
    tick: u64,
}

impl PlaylistRuntime {
    pub fn new(settings: PlaylistSettings) -> Self {
        let state = settings.seed;
        Self { settings, tracks: Vec::new(), index: 0, elapsed: 0.0,
            events: Vec::new(), state, tick: 0 }
    }

    pub fn settings(&self) -> &PlaylistSettings { &self.settings }

    pub fn tracks(&self) -> &[Track] { &self.tracks }

    pub fn index(&self) -> usize { self.index }

    pub fn elapsed(&self) -> f64 { self.elapsed }

    pub fn events(&self) -> &[PlayEvent] { &self.events }

    /// Queue a track. Names must be non-blank, durations positive and finite,
    /// ids unique and the capacity must not already be full.
    pub fn add(&mut self, track: Track) -> Result<()> {
        track.validate()?;
        if self.tracks.iter().any(|queued| queued.id == track.id) {
            return Err(KeystoneError::invalid(format!("playlist duplicate track id: {}", track.id)));
        }
        if self.tracks.len() >= self.settings.max_tracks {
            return Err(KeystoneError::invalid("playlist track capacity reached"));
        }
        self.tracks.push(track);
        Ok(())
    }

    /// Start from the first track with a clean clock and a "started" event.
    pub fn play(&mut self) -> Result<()> {
        self.index = 0;
        self.elapsed = 0.0;
        self.push_event("started");
        Ok(())
    }

    fn push_event(&mut self, kind: &str) {
        let track = self.tracks.get(self.index);
        let id = track.map(|queued| queued.id).unwrap_or(0);
        let name = track.map(|queued| queued.name.clone()).unwrap_or_default();
        self.events.push(PlayEvent { tick: self.tick, track: id, name, kind: kind.to_string() });
        if self.events.len() > 64 { self.events.remove(0); }
    }

    /// Advance playback by dt, finishing every track whose duration elapsed.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 || dt > 3600.0 {
            return Err(KeystoneError::invalid("playlist step must be in (0, 3600]"));
        }
        if self.tracks.is_empty() || self.index >= self.tracks.len() {
            // An empty queue has nothing to finish but still advances the
            // logical clock, so callers can tick safely before adding tracks.
            self.tick += 1;
            return Ok(self.report());
        }
        self.elapsed += dt;
        while self.elapsed >= self.tracks[self.index].duration {
            let duration = self.tracks[self.index].duration;
            self.push_event("finished");
            match self.settings.mode {
                PlayMode::Sequential => {
                    if self.index + 1 < self.tracks.len() {
                        self.index += 1;
                    } else {
                        // Terminal state: index == len is the stopped sentinel.
                        self.index = self.tracks.len();
                        self.elapsed = 0.0;
                        break;
                    }
                }
                PlayMode::Loop => {
                    self.index = (self.index + 1) % self.tracks.len();
                }
                PlayMode::Shuffle => {
                    self.state = self.state.wrapping_mul(LCG_MULTIPLIER)
                        .wrapping_add(LCG_INCREMENT);
                    let modulo = self.tracks.len() as u64;
                    let mut next = ((self.state >> 33) % modulo) as usize;
                    if next == self.index {
                        next = (next + 1) % self.tracks.len();
                    }
                    self.index = next;
                }
            }
                self.elapsed = (self.elapsed - duration).max(0.0).min(3600.0);
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "tracks": self.tracks.len(),
            "index": self.index,
            "elapsed": self.elapsed,
            "events": self.events.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "tracks": self.tracks.iter().map(Track::to_json).collect::<Vec<_>>(),
            "index": self.index,
            "elapsed": self.elapsed,
            "events": self.events.iter().map(PlayEvent::to_json).collect::<Vec<_>>(),
            "state": self.state,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("playlist state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported playlist schema: {schema}")));
        }
        let settings = PlaylistSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("playlist state needs settings"))?
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("tracks").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_tracks {
                return Err(KeystoneError::invalid("playlist tracks exceed capacity"));
            }
            for entry in entries {
                runtime.add(Track::from_json(entry)?)?;
            }
        }
        let index = value.get("index").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("playlist state needs an index"))?;
        let index = usize::try_from(index)
            .map_err(|_| KeystoneError::invalid("playlist index is too large"))?;
        if index > runtime.tracks.len() {
            return Err(KeystoneError::invalid("playlist index is out of range"));
        }
        runtime.index = index;
        let elapsed = value.get("elapsed").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("playlist state needs elapsed"))?;
        if !elapsed.is_finite() || elapsed < 0.0 || elapsed > 3600.0 {
            return Err(KeystoneError::invalid("playlist elapsed must be in [0, 3600]"));
        }
        runtime.elapsed = elapsed;
        if let Some(entries) = value.get("events").and_then(Value::as_array) {
            for entry in entries {
                runtime.events.push(PlayEvent::from_json(entry)?);
            }
        }
        runtime.state = value.get("state").and_then(Value::as_u64).unwrap_or(runtime.settings.seed);
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("playlist state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(PlaylistSettings::new(0, PlayMode::Sequential, 7).is_err());
        assert!(PlaylistSettings::new(1, PlayMode::Loop, 7).is_ok());
    }

    #[test]
    fn loop_wraps() {
        let mut runtime = PlaylistRuntime::new(PlaylistSettings::new(2, PlayMode::Loop, 7).unwrap());
        runtime.add(Track { id: 1, name: "a".into(), duration: 1.0 }).unwrap();
        runtime.add(Track { id: 2, name: "b".into(), duration: 1.0 }).unwrap();
        runtime.play().unwrap();
        assert_eq!(runtime.index(), 0);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.index(), 1);
        runtime.step(1.0).unwrap();
        assert_eq!(runtime.index(), 0);
        assert_eq!(runtime.report()["tick"], 2);
        let finished = runtime.events().iter().filter(|event| event.kind == "finished").count();
        assert_eq!(finished, 2);
    }
}
