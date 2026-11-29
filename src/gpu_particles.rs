//! Deterministic GPU compute particle emitters and fixed-step state.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// One particle uploaded to and integrated by the compute shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub age: f64,
    pub lifetime: f64,
}

impl ParticleState {
    pub fn alive(&self) -> bool { self.age < self.lifetime }

    pub fn report(&self) -> Value {
        json!({"position": self.position.as_array(), "velocity": self.velocity.as_array(),
            "age": self.age, "lifetime": self.lifetime})
    }
}

/// Serializable emitter with a deterministic per-sequence spawn function.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputeEmitter {
    pub id: String,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub lifetime: f64,
    pub spread: f64,
    pub seed: u64,
    pub rate: usize,
}

impl ComputeEmitter {
    pub fn new(
        id: &str, origin: Vec3, velocity: Vec3, lifetime: f64, spread: f64, seed: u64,
    ) -> Result<Self> {
        if id.trim().is_empty() || !lifetime.is_finite() || lifetime <= 0.0
            || !spread.is_finite() || spread < 0.0 {
            return Err(KeystoneError::invalid("emitter needs a name, lifetime and spread"));
        }
        origin.require_finite("emitter origin")?;
        velocity.require_finite("emitter velocity")?;
        Ok(Self { id: id.to_string(), origin, velocity, lifetime, spread, seed, rate: 2 })
    }

    fn unit(seed: u64, shift: u32) -> f64 {
        let value = (seed >> shift) & 0xffff;
        value as f64 / 65535.0 - 0.5
    }

    pub fn spawn(&self, sequence: u64) -> ParticleState {
        let mut state = self.seed.wrapping_add(sequence.wrapping_mul(0x9e3779b97f4a7c15));
        state = (state ^ (state >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        state = (state ^ (state >> 27)).wrapping_mul(0x94d049bb133111eb);
        state ^= state >> 31;
        let jitter = Vec3::new(
            Self::unit(state, 11), Self::unit(state, 27), Self::unit(state, 43)) * self.spread;
        ParticleState {
            position: self.origin + jitter,
            velocity: self.velocity + jitter * 0.25,
            age: 0.0,
            lifetime: self.lifetime,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "origin": self.origin.as_array(),
            "velocity": self.velocity.as_array(), "lifetime": self.lifetime,
            "spread": self.spread, "seed": self.seed, "rate": self.rate})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let vec = |key: &str| -> Result<Vec3> {
            let array = value.get(key).and_then(Value::as_array)
                .ok_or_else(|| KeystoneError::invalid("emitter vector is required"))?;
            if array.len() != 3 { return Err(KeystoneError::invalid("emitter vector needs three axes")); }
            let number = |index: usize| array[index].as_f64()
                .ok_or_else(|| KeystoneError::invalid("emitter vector must be numeric"));
            Ok(Vec3::new(number(0)?, number(1)?, number(2)?))
        };
        let mut emitter = Self::new(
            value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("emitter needs an id"))?,
            vec("origin")?, vec("velocity")?,
            value.get("lifetime").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("emitter needs a lifetime"))?,
            value.get("spread").and_then(Value::as_f64).unwrap_or(0.0),
            value.get("seed").and_then(Value::as_u64).unwrap_or(0),
        )?;
        if let Some(rate) = value.get("rate").and_then(Value::as_u64) {
            emitter.rate = rate as usize;
        }
        Ok(emitter)
    }
}

/// Fixed-step particle world whose state can be uploaded to GPU storage buffers.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleComputeWorld {
    capacity: usize,
    emitters: Vec<ComputeEmitter>,
    particles: Vec<ParticleState>,
    tick: u64,
    emitted: u64,
}

impl ParticleComputeWorld {
    pub fn new(capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(KeystoneError::invalid("particle capacity must be positive"));
        }
        Ok(Self { capacity, emitters: Vec::new(), particles: Vec::new(), tick: 0, emitted: 0 })
    }

    pub fn capacity(&self) -> usize { self.capacity }
    pub fn emitters(&self) -> &[ComputeEmitter] { &self.emitters }
    pub fn particles(&self) -> &[ParticleState] { &self.particles }

    pub fn add_emitter(&mut self, emitter: ComputeEmitter) -> Result<()> {
        if self.emitters.iter().any(|entry| entry.id == emitter.id) {
            return Err(KeystoneError::invalid("emitter id already exists"));
        }
        self.emitters.push(emitter);
        Ok(())
    }

    /// Emit deterministically, then integrate exactly one fixed step.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("particle step must be positive and finite"));
        }
        self.tick += 1;
        for emitter in &self.emitters {
            for _ in 0..emitter.rate {
                if self.particles.len() >= self.capacity { break; }
                self.particles.push(emitter.spawn(self.emitted));
                self.emitted += 1;
            }
        }
        for particle in &mut self.particles {
            particle.velocity.y -= 9.81 * dt;
            particle.position = particle.position + particle.velocity * dt;
            particle.age += dt;
        }
        self.particles.retain(|particle| particle.alive());
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "capacity": self.capacity, "tick": self.tick,
            "emitted": self.emitted,
            "emitters": self.emitters.iter().map(|emitter| emitter.to_json()).collect::<Vec<_>>(),
            "particles": self.particles.iter().map(|particle| particle.report()).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let capacity = value.get("capacity").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("particle capacity is required"))? as usize;
        let mut world = Self::new(capacity)?;
        if let Some(emitters) = value.get("emitters").and_then(Value::as_array) {
            for entry in emitters { world.add_emitter(ComputeEmitter::from_json(entry)?)?; }
        }
        if let Some(particles) = value.get("particles").and_then(Value::as_array) {
            for entry in particles {
                let vec = |key: &str| -> Result<Vec3> {
                    let array = entry.get(key).and_then(Value::as_array)
                        .ok_or_else(|| KeystoneError::invalid("particle vector is required"))?;
                    if array.len() != 3 { return Err(KeystoneError::invalid("particle vector needs three axes")); }
                    let number = |index: usize| array[index].as_f64()
                        .ok_or_else(|| KeystoneError::invalid("particle vector must be numeric"));
                    Ok(Vec3::new(number(0)?, number(1)?, number(2)?))
                };
                world.particles.push(ParticleState {
                    position: vec("position")?, velocity: vec("velocity")?,
                    age: entry.get("age").and_then(Value::as_f64).unwrap_or(0.0),
                    lifetime: entry.get("lifetime").and_then(Value::as_f64).unwrap_or(1.0),
                });
            }
        }
        world.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        world.emitted = value.get("emitted").and_then(Value::as_u64).unwrap_or(0);
        Ok(world)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "capacity": self.capacity,
            "emitters": self.emitters.len(), "emitted": self.emitted,
            "alive": self.particles.len()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emitter_spawn_is_deterministic() {
        let emitter = ComputeEmitter::new("a", Vec3::ZERO, Vec3::UP, 1.0, 0.5, 3).unwrap();
        assert_eq!(emitter.spawn(7), emitter.spawn(7));
        assert_ne!(emitter.spawn(7), emitter.spawn(8));
    }

    #[test]
    fn world_rejects_bad_steps() {
        let mut world = ParticleComputeWorld::new(4).unwrap();
        assert!(world.step(0.0).is_err());
    }
}
