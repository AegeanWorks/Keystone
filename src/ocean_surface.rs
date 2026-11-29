//! Deterministic ocean surface with inverse-FFT wave spectrum evaluation.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::ops::{Add, Mul, Sub};

const TWO_PI: f64 = std::f64::consts::PI * 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Add for Complex {
    type Output = Self;
    fn add(self, other: Self) -> Self { Self { re: self.re + other.re, im: self.im + other.im } }
}

impl Sub for Complex {
    type Output = Self;
    fn sub(self, other: Self) -> Self { Self { re: self.re - other.re, im: self.im - other.im } }
}

impl Mul for Complex {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self { re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re }
    }
}

fn inverse_fft(values: &mut [Complex]) {
    let n = values.len();
    if n <= 1 { return; }
    let mut j = 0usize;
    for index in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if index < j { values.swap(index, j); }
    }
    let mut width = 2usize;
    while width <= n {
        let angle = TWO_PI / width as f64;
        let root = Complex { re: angle.cos(), im: angle.sin() };
        for start in (0..n).step_by(width) {
            let mut twiddle = Complex { re: 1.0, im: 0.0 };
            for offset in 0..width / 2 {
                let even = values[start + offset];
                let odd = values[start + offset + width / 2] * twiddle;
                values[start + offset] = even + odd;
                values[start + offset + width / 2] = even - odd;
                twiddle = twiddle * root;
            }
        }
        width *= 2;
    }
    for value in values.iter_mut() {
        value.re /= n as f64;
        value.im /= n as f64;
    }
}

/// Serializable wave spectrum settings.
#[derive(Debug, Clone, PartialEq)]
pub struct WaveSpectrumSettings {
    pub grid: usize,
    pub amplitude: f64,
    pub speed: f64,
    pub seed: u64,
}

impl WaveSpectrumSettings {
    pub fn new(grid: usize, amplitude: f64, speed: f64, seed: u64) -> Result<Self> {
        if grid == 0 || !grid.is_power_of_two() || grid > 128
            || !amplitude.is_finite() || amplitude < 0.0
            || !speed.is_finite() || speed < 0.0 {
            return Err(KeystoneError::invalid("ocean spectrum settings are invalid"));
        }
        Ok(Self { grid, amplitude, speed, seed })
    }

    pub fn to_json(&self) -> Value {
        json!({"grid": self.grid, "amplitude": self.amplitude,
            "speed": self.speed, "seed": self.seed})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("grid").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("amplitude").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("speed").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
        )
    }

    pub fn report(&self) -> Value {
        json!({"grid": self.grid, "amplitude": self.amplitude, "speed": self.speed})
    }
}

/// Fixed-step inverse-FFT ocean state.
#[derive(Debug, Clone, PartialEq)]
pub struct OceanRuntime {
    settings: WaveSpectrumSettings,
    spectrum: Vec<Complex>,
    heights: Vec<f64>,
    time: f64,
    tick: u64,
}

impl OceanRuntime {
    pub fn new(settings: WaveSpectrumSettings) -> Result<Self> {
        let count = settings.grid * settings.grid;
        let mut state = settings.seed.wrapping_add(1);
        let mut spectrum = Vec::with_capacity(count);
        for y in 0..settings.grid {
            for x in 0..settings.grid {
                let frequency = 1.0 + ((x * x + y * y) as f64).sqrt() / settings.grid as f64;
                let falloff = settings.amplitude / frequency;
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let re = ((state >> 33) as f64 / (u32::MAX as f64) - 0.5) * 2.0 * falloff;
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let im = ((state >> 33) as f64 / (u32::MAX as f64) - 0.5) * 2.0 * falloff;
                spectrum.push(Complex { re, im });
            }
        }
        Ok(Self { settings, spectrum, heights: vec![0.0; count], time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &WaveSpectrumSettings { &self.settings }
    pub fn heights(&self) -> &[f64] { &self.heights }

    /// Synthesize one deterministic height field from the evolving spectrum.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("ocean step must be positive and finite"));
        }
        self.time += dt;
        let mut working = self.spectrum.clone();
        for y in 0..self.settings.grid {
            for x in 0..self.settings.grid {
                let phase = self.settings.speed * self.time * (x + y + 1) as f64;
                let rotation = Complex { re: phase.cos(), im: phase.sin() };
                working[y * self.settings.grid + x] = working[y * self.settings.grid + x] * rotation;
            }
        }
        inverse_fft(&mut working);
        for (index, value) in working.iter().enumerate() { self.heights[index] = value.re; }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn height(&self, u: f64, v: f64) -> f64 {
        let grid = self.settings.grid;
        let x = u.clamp(0.0, 1.0) * (grid - 1) as f64;
        let y = v.clamp(0.0, 1.0) * (grid - 1) as f64;
        let x0 = x as usize;
        let y0 = y as usize;
        let x1 = (x0 + 1).min(grid - 1);
        let y1 = (y0 + 1).min(grid - 1);
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let top = self.heights[y0 * grid + x0] * (1.0 - fx)
            + self.heights[y0 * grid + x1] * fx;
        let bottom = self.heights[y1 * grid + x0] * (1.0 - fx)
            + self.heights[y1 * grid + x1] * fx;
        top * (1.0 - fy) + bottom * fy
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "settings": self.settings.to_json(),
            "heights": self.heights, "time": self.time, "tick": self.tick})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = WaveSpectrumSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("ocean settings required"))?)?;
        let mut runtime = Self::new(settings)?;
        if let Some(heights) = value.get("heights").and_then(Value::as_array) {
            if heights.len() != runtime.heights.len() {
                return Err(KeystoneError::invalid("ocean height array has the wrong size"));
            }
            for (index, entry) in heights.iter().enumerate() {
                runtime.heights[index] = entry.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("ocean height must be numeric"))?;
            }
        }
        runtime.time = value.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "time": self.time,
            "grid": self.settings.grid, "texels": self.heights.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_fft_of_impulse_is_constant() {
        let mut values = vec![Complex { re: 0.0, im: 0.0 }; 8];
        values[0] = Complex { re: 1.0, im: 0.0 };
        inverse_fft(&mut values);
        assert!(values.iter().all(|value| (value.re - 0.125).abs() < 1e-9));
    }

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = OceanRuntime::new(WaveSpectrumSettings::new(4, 1.0, 1.0, 1).unwrap()).unwrap();
        assert!(runtime.step(0.0).is_err());
    }
}
