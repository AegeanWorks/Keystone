//! Deterministic trauma-based camera shake (port of `keystone.camera_shake`).

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::rng::RandomStream;
use serde_json::{json, Value};
use std::f64::consts::TAU;

fn finite(label: &str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(KeystoneError::invalid(format!("{label} must be finite")));
    }
    Ok(value)
}

/// One sampled shake offset: translation plus yaw and pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShakeOffset {
    pub position: Vec3,
    pub yaw: f64,
    pub pitch: f64,
}

impl Default for ShakeOffset {
    fn default() -> Self {
        Self { position: Vec3::ZERO, yaw: 0.0, pitch: 0.0 }
    }
}

/// Accumulate trauma, decay it, and sample a deterministic sine-noise offset.
#[derive(Clone)]
pub struct CameraShake {
    pub amplitude: f64,
    pub rotation_amplitude: f64,
    pub frequency: f64,
    pub decay: f64,
    pub trauma: f64,
    pub elapsed: f64,
    phases: [f64; 12],
}

impl CameraShake {
    pub fn new(
        seed: u64, amplitude: f64, rotation_amplitude: f64, frequency: f64, decay: f64,
    ) -> Result<Self> {
        let amplitude = finite("camera shake amplitude", amplitude)?;
        let rotation_amplitude = finite("camera shake rotation amplitude", rotation_amplitude)?;
        let frequency = finite("camera shake frequency", frequency)?;
        let decay = finite("camera shake decay", decay)?;
        if amplitude < 0.0 || rotation_amplitude < 0.0 {
            return Err(KeystoneError::invalid("camera shake amplitudes must be non-negative"));
        }
        if frequency <= 0.0 || decay <= 0.0 {
            return Err(KeystoneError::invalid("camera shake frequency and decay must be positive"));
        }
        let mut rng = RandomStream::new(seed);
        let mut phases = [0.0f64; 12];
        for phase in &mut phases { *phase = rng.random() * TAU; }
        Ok(Self {
            amplitude, rotation_amplitude, frequency, decay,
            trauma: 0.0, elapsed: 0.0, phases,
        })
    }

    pub fn with_defaults(seed: u64) -> Self {
        Self::new(seed, 0.18, 0.025, 16.0, 1.8).expect("default shake parameters are valid")
    }

    /// Add trauma, clamped to the unit range.
    pub fn add(&mut self, amount: f64) -> Result<()> {
        let amount = finite("camera shake trauma", amount)?;
        if amount < 0.0 {
            return Err(KeystoneError::invalid("camera shake trauma must be non-negative"));
        }
        self.trauma = (self.trauma + amount).min(1.0);
        Ok(())
    }

    /// Advance time and decay trauma linearly.
    pub fn update(&mut self, dt: f64) -> Result<()> {
        let dt = finite("camera shake dt", dt)?;
        if dt < 0.0 {
            return Err(KeystoneError::invalid("camera shake dt must be non-negative"));
        }
        self.elapsed += dt;
        self.trauma = crate::edge_state_cores::shake::decay(self.trauma, dt, self.decay)
            .map_err(KeystoneError::invalid)?;
        Ok(())
    }

    pub fn reset(&mut self) {
        self.trauma = 0.0;
        self.elapsed = 0.0;
    }

    fn noise(&self, channel: usize, multiplier: f64) -> f64 {
        let angle = self.elapsed * self.frequency * TAU;
        let first = (angle + self.phases[channel]).sin();
        let second = (angle * 1.73 + self.phases[channel + 1]).sin();
        (0.6 * first + 0.4 * second) * multiplier
    }

    /// Return the current offset; zero trauma is exactly zero.
    pub fn sample(&self) -> ShakeOffset {
        let strength = self.trauma * self.trauma;
        if strength <= 0.0 { return ShakeOffset::default(); }
        let position = Vec3::new(
            self.noise(0, strength * self.amplitude),
            self.noise(2, strength * self.amplitude),
            self.noise(4, strength * self.amplitude * 0.5),
        );
        ShakeOffset {
            position,
            yaw: self.noise(6, strength * self.rotation_amplitude),
            pitch: self.noise(8, strength * self.rotation_amplitude),
        }
    }
}

/// A JSON-safe summary of a shake state and its current offset.
pub fn shake_report(shake: &CameraShake) -> Value {
    let offset = shake.sample();
    let r = |value: f64| (value * 1e6).round() / 1e6;
    json!({
        "schema": 1,
        "trauma": r(shake.trauma),
        "position": [r(offset.position.x), r(offset.position.y), r(offset.position.z)],
        "yaw": r(offset.yaw),
        "pitch": r(offset.pitch),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_trauma_is_exactly_zero() {
        let shake = CameraShake::with_defaults(3);
        assert_eq!(shake.sample(), ShakeOffset::default());
    }

    #[test]
    fn deterministic_sample_and_decay() {
        let mut a = CameraShake::with_defaults(9);
        let mut b = CameraShake::with_defaults(9);
        a.add(0.5).unwrap();
        b.add(0.5).unwrap();
        a.update(0.1).unwrap();
        b.update(0.1).unwrap();
        assert_eq!(a.sample(), b.sample());
        assert!(a.trauma < 0.5 && a.trauma > 0.0);
        let report = shake_report(&a);
        assert_eq!(report["schema"], 1);
        a.update(10.0).unwrap();
        assert_eq!(a.sample(), ShakeOffset::default());
    }

    #[test]
    fn validation() {
        assert!(CameraShake::new(0, -1.0, 0.0, 1.0, 1.0).is_err());
        assert!(CameraShake::new(0, 1.0, 0.0, 0.0, 1.0).is_err());
        let mut shake = CameraShake::with_defaults(0);
        assert!(shake.add(-0.1).is_err());
        assert!(shake.update(-0.1).is_err());
    }
}
