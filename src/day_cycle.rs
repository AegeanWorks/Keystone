//! Deterministic time-of-day and weather director (CPU-only).
//!
//! Sun elevation and all three weather weights are pure functions of simulated
//! time, so a replay can restore its state from JSON and continue exactly.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable configuration for the day/weather director.
pub struct DayCycleSettings {
    cycle_seconds: f64,
    sunrise: f64,
    sunset: f64,
    blend_seconds: f64,
    max_elevation: f64,
    weather_period: f64,
}

impl DayCycleSettings {
    pub fn new(
        cycle_seconds: f64,
        sunrise: f64,
        sunset: f64,
        blend_seconds: f64,
        max_elevation: f64,
        weather_period: f64,
    ) -> Result<Self> {
        if !cycle_seconds.is_finite() || cycle_seconds <= 0.0 {
            return Err(KeystoneError::invalid("cycle_seconds must be positive and finite"));
        }
        if !sunrise.is_finite() || !sunset.is_finite()
            || sunrise < 0.0 || sunrise >= sunset || sunset > 1.0
        {
            return Err(KeystoneError::invalid(
                "day window must satisfy 0 <= sunrise < sunset <= 1",
            ));
        }
        if !blend_seconds.is_finite() || blend_seconds <= 0.0 {
            return Err(KeystoneError::invalid("blend_seconds must be positive and finite"));
        }
        if !max_elevation.is_finite() || max_elevation <= 0.0 {
            return Err(KeystoneError::invalid("max_elevation must be positive and finite"));
        }
        if !weather_period.is_finite() || weather_period <= 0.0 {
            return Err(KeystoneError::invalid("weather_period must be positive and finite"));
        }
        Ok(Self {
            cycle_seconds,
            sunrise,
            sunset,
            blend_seconds,
            max_elevation,
            weather_period,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "cycle_seconds": self.cycle_seconds,
            "sunrise": self.sunrise,
            "sunset": self.sunset,
            "blend_seconds": self.blend_seconds,
            "max_elevation": self.max_elevation,
            "weather_period": self.weather_period,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let number = |key: &str| -> f64 { value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN) };
        Self::new(
            number("cycle_seconds"),
            number("sunrise"),
            number("sunset"),
            number("blend_seconds"),
            number("max_elevation"),
            number("weather_period"),
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "cycle_seconds": self.cycle_seconds,
            "sunrise": self.sunrise,
            "sunset": self.sunset,
        })
    }
}

/// One deterministic weather readout.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSample {
    pub phase: f64,
    pub sun_elevation: f64,
    pub daylight: f64,
    pub wind_weight: f64,
    pub cloud_weight: f64,
    pub fog_weight: f64,
}

/// Fixed-step day/weather director with replayable state.
pub struct DayCycleRuntime {
    settings: DayCycleSettings,
    time: f64,
    tick: u64,
    sample: WeatherSample,
}

impl DayCycleRuntime {
    pub fn new(settings: DayCycleSettings) -> Result<Self> {
        let sample = Self::sample_at(&settings, 0.0);
        Ok(Self { settings, time: 0.0, tick: 0, sample })
    }

    pub fn settings(&self) -> &DayCycleSettings { &self.settings }
    pub fn sample(&self) -> &WeatherSample { &self.sample }
    pub fn time(&self) -> f64 { self.time }

    /// Pure sample of the sun arc and weather bands at an absolute time.
    pub fn sample_at(settings: &DayCycleSettings, time: f64) -> WeatherSample {
        let tau = std::f64::consts::TAU;
        let phase = ((time / settings.cycle_seconds) % 1.0 + 1.0) % 1.0;
        let sun_elevation = if phase >= settings.sunrise && phase < settings.sunset {
            settings.max_elevation
                * (((phase - settings.sunrise) / (settings.sunset - settings.sunrise))
                    * std::f64::consts::PI)
                    .sin()
        } else {
            -settings.max_elevation
                * ((((phase - settings.sunset + 1.0) % 1.0)
                    / (1.0 - settings.sunset + settings.sunrise))
                    * std::f64::consts::PI)
                    .sin()
        };
        let scale = settings.max_elevation * (0.1 + settings.blend_seconds / settings.cycle_seconds);
        let t = (sun_elevation / scale).max(0.0).min(1.0);
        let daylight = t * t * (3.0 - 2.0 * t);
        let wind_weight = 0.5 + 0.5 * (time * tau / settings.weather_period).sin();
        let cloud_weight = 0.5 + 0.5 * (time * tau / (settings.weather_period * 0.5)).cos();
        let fog_weight = (0.5 + 0.5 * (time * tau / (settings.weather_period * 0.25)).sin())
            * (1.0 - 0.5 * daylight);
        WeatherSample {
            phase,
            sun_elevation,
            daylight,
            wind_weight,
            cloud_weight,
            fog_weight,
        }
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("day-cycle dt must be positive and finite"));
        }
        self.time += dt;
        self.sample = Self::sample_at(&self.settings, self.time);
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "time": self.time,
            "tick": self.tick,
            "sample": {
                "phase": self.sample.phase,
                "sun_elevation": self.sample.sun_elevation,
                "daylight": self.sample.daylight,
                "wind_weight": self.sample.wind_weight,
                "cloud_weight": self.sample.cloud_weight,
                "fog_weight": self.sample.fog_weight,
            },
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = DayCycleSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("day-cycle settings required"))?,
        )?;
        let time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !time.is_finite() {
            return Err(KeystoneError::invalid("day-cycle time must be finite"));
        }
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        let sample = Self::sample_at(&settings, time);
        Ok(Self { settings, time, tick, sample })
    }

    pub fn report(&self) -> Value {
        json!({
            "tick": self.tick,
            "time": self.time,
            "phase": self.sample.phase,
            "daylight": self.sample.daylight,
            "sun_elevation": self.sample.sun_elevation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_window() {
        assert!(DayCycleSettings::new(120.0, 0.8, 0.2, 5.0, 1.2, 40.0).is_err());
        assert!(DayCycleSettings::new(120.0, -0.1, 0.75, 5.0, 1.2, 40.0).is_err());
        assert!(DayCycleSettings::new(120.0, 0.25, 1.2, 5.0, 1.2, 40.0).is_err());
        assert!(DayCycleSettings::new(120.0, 0.5, 0.5, 5.0, 1.2, 40.0).is_err());
        assert!(DayCycleSettings::new(0.0, 0.25, 0.75, 5.0, 1.2, 40.0).is_err());
        assert!(DayCycleSettings::new(120.0, 0.25, 0.75, 0.0, 1.2, 40.0).is_err());
        assert!(DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, f64::NAN, 40.0).is_err());
        assert!(DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, -1.0).is_err());
    }

    #[test]
    fn noon_is_brighter_than_midnight() {
        let settings = DayCycleSettings::new(120.0, 0.25, 0.75, 5.0, 1.2, 40.0).unwrap();
        let noon = DayCycleRuntime::sample_at(&settings, 60.0);
        let midnight = DayCycleRuntime::sample_at(&settings, 0.0);
        assert!(noon.sun_elevation > 0.0);
        assert!(midnight.sun_elevation < 0.0);
        assert!(noon.daylight > midnight.daylight);
        assert!(noon.daylight > 0.9);
        assert!(midnight.daylight < 0.01);
    }
}
