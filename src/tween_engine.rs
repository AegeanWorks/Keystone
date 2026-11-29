//! Deterministic, CPU-only tween engine with capped replayable events.
//!
//! Tweens are advanced in ascending id order and every derived value is a pure
//! function of from/to/duration/elapsed/easing, so two runtimes fed the
//! same operations always publish identical reports and JSON snapshots.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Interpolation curve applied to a tween's normalised time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    QuadIn,
    QuadOut,
    QuadInOut,
    CubicOut,
}

impl Easing {
    pub fn as_str(self) -> &'static str {
        match self {
            Easing::Linear => "linear",
            Easing::QuadIn => "quad_in",
            Easing::QuadOut => "quad_out",
            Easing::QuadInOut => "quad_in_out",
            Easing::CubicOut => "cubic_out",
        }
    }

    pub fn from_str(text: &str) -> Result<Self> {
        match text {
            "linear" => Ok(Easing::Linear),
            "quad_in" | "quadin" | "quad-in" => Ok(Easing::QuadIn),
            "quad_out" | "quadout" | "quad-out" => Ok(Easing::QuadOut),
            "quad_in_out" | "quadinout" | "quad-in-out" => Ok(Easing::QuadInOut),
            "cubic_out" | "cubicout" | "cubic-out" => Ok(Easing::CubicOut),
            _ => Err(KeystoneError::invalid("unknown tween easing")),
        }
    }

    /// Eased factor for a normalised time, clamped to [0, 1].
    pub fn factor(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::QuadIn => t * t,
            Easing::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::QuadInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0) * (-2.0 * t + 2.0) / 2.0
                }
            }
            Easing::CubicOut => 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t),
        }
    }
}

/// One tween definition plus its live progress.
#[derive(Debug, Clone, PartialEq)]
pub struct Tween {
    pub id: u32,
    pub from: f64,
    pub to: f64,
    pub duration: f64,
    pub elapsed: f64,
    pub easing: Easing,
}

impl Tween {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "from": self.from,
            "to": self.to,
            "duration": self.duration,
            "elapsed": self.elapsed,
            "easing": self.easing.as_str(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .and_then(|raw| u32::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("tween needs an integer id"))?;
        let easing = Easing::from_str(
            value.get("easing").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("tween needs an easing"))?,
        )?;
        let tween = Self {
            id,
            from: f64_field(value, "from")?,
            to: f64_field(value, "to")?,
            duration: f64_field(value, "duration")?,
            elapsed: f64_field(value, "elapsed")?,
            easing,
        };
        validate_tween(&tween, true)?;
        Ok(tween)
    }
}

/// Fixed capacities for registered tweens and retained events.
#[derive(Debug, Clone, PartialEq)]
pub struct TweenSettings {
    pub max_tweens: usize,
    pub max_events: usize,
}

fn usize_field(value: &Value, key: &str) -> Result<usize> {
    let raw = value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("tween settings need {key}")))?;
    usize::try_from(raw)
        .map_err(|_| KeystoneError::invalid(format!("tween {key} is too large")))
}

fn f64_field(value: &Value, key: &str) -> Result<f64> {
    value.get(key).and_then(Value::as_f64)
        .ok_or_else(|| KeystoneError::invalid(format!("tween needs numeric {key}")))
}

fn validate_tween(tween: &Tween, allow_started: bool) -> Result<()> {
    if !tween.from.is_finite() || !tween.to.is_finite() {
        return Err(KeystoneError::invalid("tween from and to must be finite"));
    }
    if !tween.duration.is_finite() || tween.duration <= 0.0 {
        return Err(KeystoneError::invalid("tween duration must be positive and finite"));
    }
    if !tween.elapsed.is_finite() || tween.elapsed < 0.0 || tween.elapsed > tween.duration {
        return Err(KeystoneError::invalid("tween elapsed must be within its duration"));
    }
    if !allow_started && tween.elapsed != 0.0 {
        return Err(KeystoneError::invalid("a new tween must start at elapsed zero"));
    }
    Ok(())
}

impl TweenSettings {
    pub fn new(max_tweens: usize, max_events: usize) -> Result<Self> {
        if max_tweens == 0 || max_events == 0 {
            return Err(KeystoneError::invalid("tween capacities must be positive"));
        }
        Ok(Self { max_tweens, max_events })
    }

    pub fn to_json(&self) -> Value {
        json!({"max_tweens": self.max_tweens, "max_events": self.max_events})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(usize_field(value, "max_tweens")?, usize_field(value, "max_events")?)
    }

    pub fn report(&self) -> Value { self.to_json() }
}

/// One immutable record in the retained tween event stream.
#[derive(Debug, Clone, PartialEq)]
pub struct TweenEvent {
    pub tick: u64,
    pub id: u32,
    pub kind: String,
    pub value: f64,
}

impl TweenEvent {
    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "id": self.id, "kind": self.kind, "value": self.value})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("tween event needs a tick"))?;
        let id = value.get("id").and_then(Value::as_u64)
            .and_then(|raw| u32::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("tween event needs an integer id"))?;
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("tween event needs a kind"))?;
        Ok(Self {
            tick,
            id,
            kind: kind.to_string(),
            value: f64_field(value, "value")?,
        })
    }
}

/// Fixed-step deterministic tween state. Iteration follows ascending tween id.
pub struct TweenRuntime {
    settings: TweenSettings,
    tweens: Vec<Tween>,
    events: Vec<TweenEvent>,
    tick: u64,
}

impl TweenRuntime {
    pub fn new(settings: TweenSettings) -> Self {
        Self { settings, tweens: Vec::new(), events: Vec::new(), tick: 0 }
    }

    pub fn settings(&self) -> &TweenSettings { &self.settings }
    pub fn tweens(&self) -> &[Tween] { &self.tweens }
    pub fn events(&self) -> &[TweenEvent] { &self.events }

    /// Register a fresh tween, inserting it in ascending id order.
    pub fn add(&mut self, tween: Tween) -> Result<()> {
        validate_tween(&tween, false)?;
        if self.tweens.iter().any(|existing| existing.id == tween.id) {
            return Err(KeystoneError::invalid(format!("tween id already exists: {}", tween.id)));
        }
        if self.tweens.len() >= self.settings.max_tweens {
            return Err(KeystoneError::invalid("tween capacity reached"));
        }
        let position = self.tweens.iter().position(|existing| existing.id > tween.id)
            .unwrap_or(self.tweens.len());
        self.tweens.insert(position, tween);
        Ok(())
    }

    fn value_for(tween: &Tween, t: f64) -> Result<f64> {
        let value = tween.from + (tween.to - tween.from) * tween.easing.factor(t);
        if !value.is_finite() {
            return Err(KeystoneError::state("tween value is not finite"));
        }
        Ok(value)
    }

    fn push_event(&mut self, id: u32, kind: &str, value: f64) {
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(TweenEvent {
            tick: self.tick,
            id,
            kind: kind.to_string(),
            value,
        });
    }

    fn completed(tween: &Tween) -> bool { tween.elapsed >= tween.duration }

    /// Current value of a tween, evaluated without mutating the runtime.
    pub fn value(&self, id: u32) -> Result<f64> {
        let tween = self.tweens.iter().find(|tween| tween.id == id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown tween: {id}")))?;
        Self::value_for(tween, tween.elapsed / tween.duration)
    }

    /// Advance every tween by dt, emitting one complete event per tween.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("tween step must be positive and finite"));
        }
        let updates: Vec<(usize, f64, bool, f64)> = self.tweens.iter().enumerate()
            .map(|(index, tween)| {
                let was_complete = Self::completed(tween);
                let elapsed = (tween.elapsed + dt).min(tween.duration);
                let value = Self::value_for(tween, elapsed / tween.duration)?;
                let just_completed = !was_complete && elapsed >= tween.duration;
                Ok((index, elapsed, just_completed, value))
            })
            .collect::<Result<Vec<_>>>()?;
        for (index, elapsed, just_completed, value) in updates {
            self.tweens[index].elapsed = elapsed;
            if just_completed {
                let id = self.tweens[index].id;
                let announced = self.events.iter()
                    .any(|event| event.id == id && event.kind == "complete");
                if !announced {
                    self.push_event(id, "complete", value);
                }
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "tweens": self.tweens.len(),
            "active": self.tweens.iter().filter(|tween| !Self::completed(tween)).count(),
            "events": self.events.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "tweens": self.tweens.iter().map(Tween::to_json).collect::<Vec<_>>(),
            "events": self.events.iter().map(TweenEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("tween state needs a schema"))?;
        if schema != 1 {
            return Err(KeystoneError::invalid(format!("unsupported tween schema: {schema}")));
        }
        let settings = TweenSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("tween state needs settings"))?,
        )?;
        let mut runtime = Self::new(settings);
        if let Some(entries) = value.get("tweens").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_tweens {
                return Err(KeystoneError::invalid("tween history exceeds capacity"));
            }
            for entry in entries {
                let tween = Tween::from_json(entry)?;
                if runtime.tweens.iter().any(|existing| existing.id == tween.id) {
                    return Err(KeystoneError::invalid("tween state has duplicate ids"));
                }
                runtime.tweens.push(tween);
            }
        }
        runtime.tweens.sort_by_key(|tween| tween.id);
        if let Some(entries) = value.get("events").and_then(Value::as_array) {
            if entries.len() > runtime.settings.max_events {
                return Err(KeystoneError::invalid("tween event history exceeds capacity"));
            }
            for entry in entries {
                runtime.events.push(TweenEvent::from_json(entry)?);
            }
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("tween state needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(TweenSettings::new(0, 4).is_err());
        assert!(TweenSettings::new(4, 0).is_err());
        let settings = TweenSettings::new(1, 1).unwrap();
        assert_eq!(TweenSettings::from_json(&settings.to_json()).unwrap(), settings);
        assert_eq!(settings.report()["max_tweens"], 1);
    }

    #[test]
    fn easing_is_bounded() {
        for easing in [
            Easing::Linear,
            Easing::QuadIn,
            Easing::QuadOut,
            Easing::QuadInOut,
            Easing::CubicOut,
        ] {
            assert_eq!(easing.factor(0.0), 0.0);
            assert_eq!(easing.factor(1.0), 1.0);
            let mut previous = -1.0;
            for sample in 0..=100 {
                let factor = easing.factor(sample as f64 / 100.0);
                assert!((0.0..=1.0).contains(&factor), "{:?} left bounds", easing);
                assert!(factor >= previous, "{:?} regressed at {sample}", easing);
                previous = factor;
            }
            assert_eq!(Easing::from_str(easing.as_str()).unwrap(), easing);
        }
    }
}
