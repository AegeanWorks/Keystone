//! Deterministic SPH-like fluid field with replayable particle state (CPU only).
//!
//! A small fixed-size particle set advances in fixed steps: Gaussian kernel
//! densities, a pressure term, weighted viscosity, gravity and damping. All
//! arithmetic is scalar f64 in stable id order, so replays are bit-identical.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Serializable settings for the CPU-only fluid field.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidSettings {
    pub particle_count: usize,
    pub radius: f64,
    pub stiffness: f64,
    pub viscosity: f64,
    pub gravity: f64,
    pub damping: f64,
    pub bounds: f64,
}

impl FluidSettings {
    pub fn new(
        particle_count: usize, radius: f64, stiffness: f64, viscosity: f64,
        gravity: f64, damping: f64, bounds: f64,
    ) -> Result<Self> {
        if !(2..=64).contains(&particle_count)
            || !radius.is_finite() || radius <= 0.0
            || !stiffness.is_finite() || stiffness < 0.0
            || !viscosity.is_finite() || !(0.0..=1.0).contains(&viscosity)
            || !gravity.is_finite()
            || !damping.is_finite() || !(0.0..=1.0).contains(&damping)
            || !bounds.is_finite() || bounds <= 0.0 {
            return Err(KeystoneError::invalid("fluid settings are invalid"));
        }
        Ok(Self { particle_count, radius, stiffness, viscosity, gravity, damping, bounds })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "particle_count": self.particle_count,
            "radius": self.radius,
            "stiffness": self.stiffness,
            "viscosity": self.viscosity,
            "gravity": self.gravity,
            "damping": self.damping,
            "bounds": self.bounds,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("particle_count").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("radius").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("stiffness").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("viscosity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("gravity").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("damping").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("bounds").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "particle_count": self.particle_count,
            "radius": self.radius,
            "bounds": self.bounds,
        })
    }
}

/// One fluid particle in replay order.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidParticle {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub density: f64,
}

impl FluidParticle {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "x": self.x, "y": self.y,
            "vx": self.vx, "vy": self.vy, "density": self.density,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Ok(Self {
            id: value.get("id").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("fluid particle needs id"))? as u32,
            x: value.get("x").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("fluid particle needs x"))?,
            y: value.get("y").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("fluid particle needs y"))?,
            vx: value.get("vx").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("fluid particle needs vx"))?,
            vy: value.get("vy").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("fluid particle needs vy"))?,
            density: value.get("density").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("fluid particle needs density"))?,
        })
    }
}

/// Fixed-step CPU fluid solver with replayable state.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidRuntime {
    settings: FluidSettings,
    particles: Vec<FluidParticle>,
    time: f64,
    tick: u64,
}

impl FluidRuntime {
    pub fn new(settings: FluidSettings) -> Result<Self> {
        let count = settings.particle_count;
        let cols = ((count as f64).sqrt().ceil() as usize).max(1);
        let rows = (count + cols - 1) / cols;
        let mut particles = Vec::with_capacity(count);
        for index in 0..count {
            let col = index % cols;
            let row = index / cols;
            particles.push(FluidParticle {
                id: index as u32,
                x: (col as f64 + 0.5) / cols as f64 * settings.bounds,
                y: (row as f64 + 0.5) / rows as f64 * settings.bounds,
                vx: 0.0,
                vy: 0.0,
                density: 0.0,
            });
        }
        Ok(Self { settings, particles, time: 0.0, tick: 0 })
    }

    pub fn settings(&self) -> &FluidSettings { &self.settings }
    pub fn particles(&self) -> &[FluidParticle] { &self.particles }
    pub fn time(&self) -> f64 { self.time }

    /// Advance one fixed tick. Forces use the previous positions/velocities so
    /// the update order cannot change the result.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 || dt > 0.25 {
            return Err(KeystoneError::invalid("fluid step dt must be in (0, 0.25]"));
        }
        let radius = self.settings.radius;
        let radius_sq = radius * radius;
        let stiffness = self.settings.stiffness;
        let viscosity = self.settings.viscosity;
        let gravity = self.settings.gravity;
        let damping = self.settings.damping;
        let bounds = self.settings.bounds;
        let previous = self.particles.clone();
        let count = previous.len();

        // Gaussian kernel density, summed in fixed id order.
        let mut densities = vec![0.0_f64; count];
        for i in 0..count {
            let mut density = 0.0;
            for j in 0..count {
                if i == j { continue; }
                let dx = previous[i].x - previous[j].x;
                let dy = previous[i].y - previous[j].y;
                density += (-(dx * dx + dy * dy) / radius_sq).exp();
            }
            densities[i] = density;
        }

        for i in 0..count {
            let p = &previous[i];
            let pressure = stiffness * (densities[i] - 1.0);
            let (mut px, mut py) = (0.0, 0.0);
            let (mut avg_vx, mut avg_vy, mut weight_sum) = (0.0, 0.0, 0.0);
            for j in 0..count {
                if i == j { continue; }
                let q = &previous[j];
                let dx = p.x - q.x;
                let dy = p.y - q.y;
                let weight = (-(dx * dx + dy * dy) / radius_sq).exp();
                let dist = dx.hypot(dy);
                if dist > 1e-12 {
                    px += pressure * weight * dx / dist;
                    py += pressure * weight * dy / dist;
                }
                avg_vx += weight * q.vx;
                avg_vy += weight * q.vy;
                weight_sum += weight;
            }
            if weight_sum > 0.0 {
                avg_vx /= weight_sum;
                avg_vy /= weight_sum;
            } else {
                avg_vx = p.vx;
                avg_vy = p.vy;
            }

            let mut vx = (p.vx + (px + viscosity * (avg_vx - p.vx)) * dt) * (1.0 - damping);
            let mut vy = (p.vy + (-gravity + py + viscosity * (avg_vy - p.vy)) * dt)
                * (1.0 - damping);
            let mut x = p.x + vx * dt;
            let mut y = p.y + vy * dt;
            if x < 0.0 {
                x = 0.0;
                vx = -vx * 0.5;
            } else if x > bounds {
                x = bounds;
                vx = -vx * 0.5;
            }
            if y < 0.0 {
                y = 0.0;
                vy = -vy * 0.5;
            } else if y > bounds {
                y = bounds;
                vy = -vy * 0.5;
            }

            let out = &mut self.particles[i];
            out.vx = vx;
            out.vy = vy;
            out.x = x;
            out.y = y;
            out.density = densities[i];
        }

        self.time += dt;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "particles": self.particles.iter().map(|particle| particle.to_json())
                .collect::<Vec<_>>(),
            "time": self.time,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let settings = FluidSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("fluid settings required"))?,
        )?;
        let mut runtime = Self::new(settings)?;
        let particles = value.get("particles").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("fluid particles required"))?;
        if particles.len() != runtime.particles.len() {
            return Err(KeystoneError::invalid("fluid particle array has wrong size"));
        }
        for (target, source) in runtime.particles.iter_mut().zip(particles.iter()) {
            *target = FluidParticle::from_json(source)?;
        }
        runtime.time = value.get("time").and_then(Value::as_f64).unwrap_or(f64::NAN);
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        let mut density_min = f64::INFINITY;
        let mut density_max = f64::NEG_INFINITY;
        let mut energy = 0.0;
        for particle in &self.particles {
            density_min = density_min.min(particle.density);
            density_max = density_max.max(particle.density);
            energy += 0.5 * (particle.vx * particle.vx + particle.vy * particle.vy)
                + self.settings.gravity * particle.y;
        }
        if self.particles.is_empty() {
            density_min = 0.0;
            density_max = 0.0;
        }
        json!({
            "schema": 1,
            "tick": self.tick,
            "time": self.time,
            "particles": self.particles.len(),
            "density_min": density_min,
            "density_max": density_max,
            "energy": energy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_count() {
        assert!(FluidSettings::new(1, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0).is_err());
        assert!(FluidSettings::new(65, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0).is_err());
        assert!(FluidSettings::new(16, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0).is_ok());
    }

    #[test]
    fn step_rejects_bad_dt() {
        let mut runtime = FluidRuntime::new(
            FluidSettings::new(16, 0.5, 1.0, 0.1, 9.8, 0.01, 4.0).unwrap(),
        ).unwrap();
        assert!(runtime.step(f64::NAN).is_err());
        assert!(runtime.step(0.0).is_err());
        assert!(runtime.step(-1.0 / 120.0).is_err());
        assert!(runtime.step(f64::INFINITY).is_err());
    }
}
