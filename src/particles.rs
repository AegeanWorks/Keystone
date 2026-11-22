//! Deterministic CPU particles: emitters, systems and reports.
//! Port of `keystone.particles`.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use crate::physics::AABB;
use crate::py_random::PyRandom;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const POINT_SKIN: f64 = 1e-9;
pub const REST_SPEED: f64 = 0.05;

type FlatBox = [f64; 6]; // cx, cy, cz, hx, hy, hz

/// One live particle.
#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    pub position: Vec3,
    pub velocity: Vec3,
    pub age: f64,
    pub lifetime: f64,
    pub size: f64,
    pub seed: u64,
    pub emitter: String,
}

impl Particle {
    pub fn new(
        position: Vec3, velocity: Vec3, age: f64, lifetime: f64, size: f64,
        seed: u64, emitter: impl Into<String>,
    ) -> Result<Self> {
        position.require_finite("particle position")?;
        velocity.require_finite("particle velocity")?;
        if !age.is_finite() || age < 0.0 { return Err(KeystoneError::invalid("particle age must be non-negative")); }
        if !lifetime.is_finite() || lifetime <= 0.0 { return Err(KeystoneError::invalid("particle lifetime must be positive")); }
        if !size.is_finite() || size <= 0.0 { return Err(KeystoneError::invalid("particle size must be positive")); }
        Ok(Self { position, velocity, age, lifetime, size, seed, emitter: emitter.into() })
    }

    pub fn alive(&self) -> bool { self.age < self.lifetime }
}

/// Deterministic spawn recipe.
#[derive(Debug, Clone, PartialEq)]
pub struct Emitter {
    pub name: String,
    pub rate: f64,
    pub lifetime: f64,
    pub speed: f64,
    pub spread: f64,
    pub direction: Vec3,
    pub gravity: Vec3,
    pub drag: f64,
    pub size: f64,
    pub seed: u64,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            name: "emitter".to_string(), rate: 10.0, lifetime: 1.0, speed: 2.0,
            spread: 0.5, direction: Vec3::UP, gravity: Vec3::new(0.0, -2.0, 0.0),
            drag: 0.0, size: 1.0, seed: 7,
        }
    }
}

impl Emitter {
    pub fn new(
        name: &str, rate: f64, lifetime: f64, speed: f64, spread: f64,
        direction: Vec3, gravity: Vec3, drag: f64, size: f64, seed: u64,
    ) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("emitter name must be non-blank")); }
        for (label, value) in [("rate", rate), ("lifetime", lifetime), ("speed", speed), ("spread", spread), ("drag", drag), ("size", size)] {
            if !value.is_finite() { return Err(KeystoneError::invalid(format!("emitter {label} must be finite"))); }
        }
        if rate < 0.0 || lifetime <= 0.0 || speed < 0.0 || spread < 0.0 || drag < 0.0 || size <= 0.0 {
            return Err(KeystoneError::invalid("emitter parameters out of range"));
        }
        direction.require_finite("emitter direction")?;
        gravity.require_finite("emitter gravity")?;
        Ok(Self {
            name: name.to_string(), rate, lifetime, speed, spread,
            direction, gravity, drag, size, seed,
        })
    }

    /// Spawn one particle deterministically from the emitter seed and index.
    pub fn spawn(&self, index: u64, origin: Option<Vec3>) -> Result<Particle> {
        let base = origin.unwrap_or(Vec3::ZERO);
        base.require_finite("particle origin")?;
        let combined = (self.seed.wrapping_mul(2654435761).wrapping_add(index.wrapping_mul(40503))) & 0xffff_ffff;
        let mut rng = PyRandom::new(combined);
        let direction = Vec3::new(
            self.direction.x + rng.uniform(-self.spread, self.spread)?,
            self.direction.y + rng.uniform(-self.spread, self.spread)?,
            self.direction.z + rng.uniform(-self.spread, self.spread)?,
        );
        let length = direction.length();
        let direction = if length < 1e-12 {
            let normalized = self.direction.normalized();
            if normalized.length_squared() < 1e-12 { Vec3::UP } else { normalized }
        } else { direction / length };
        let lifetime = self.lifetime * rng.uniform(0.75, 1.25)?;
        Particle::new(
            base, direction * self.speed, 0.0, lifetime, self.size, index, self.name.clone(),
        )
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "name": self.name,
            "rate": self.rate,
            "lifetime": self.lifetime,
            "speed": self.speed,
            "spread": self.spread,
            "direction": self.direction.as_array(),
            "gravity": self.gravity.as_array(),
            "drag": self.drag,
            "size": self.size,
            "seed": self.seed,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("emitter document must be a mapping"))?;
        let schema = obj.get("schema").and_then(Value::as_u64).unwrap_or(1);
        if schema != 1 { return Err(KeystoneError::invalid("unsupported emitter schema")); }
        let number = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Number(n)) => n.as_f64().filter(|v| v.is_finite())
                    .ok_or_else(|| KeystoneError::invalid(format!("emitter {key} must be finite"))),
                _ => Err(KeystoneError::invalid(format!("emitter {key} must be finite"))),
            }
        };
        let vector = |key: &str, default: [f64; 3]| -> Result<Vec3> {
            match obj.get(key) {
                None => Ok(Vec3::new(default[0], default[1], default[2])),
                Some(Value::Array(items)) if items.len() == 3 => {
                    let values: Result<Vec<f64>> = items.iter().map(|v| v.as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| KeystoneError::invalid(format!("emitter {key} must have three values")))).collect();
                    let values = values?;
                    Ok(Vec3::new(values[0], values[1], values[2]))
                }
                _ => Err(KeystoneError::invalid(format!("emitter {key} must have three values"))),
            }
        };
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("emitter");
        let seed = obj.get("seed").and_then(Value::as_u64).unwrap_or(7);
        Self::new(
            name, number("rate", 10.0)?, number("lifetime", 1.0)?, number("speed", 2.0)?,
            number("spread", 0.5)?, vector("direction", [0.0, 1.0, 0.0])?,
            vector("gravity", [0.0, -2.0, 0.0])?, number("drag", 0.0)?,
            number("size", 1.0)?, seed,
        )
    }
}

fn depenetrate_static(position: Vec3, flat: &[FlatBox]) -> Vec3 {
    let (px, py, pz) = (position.x, position.y, position.z);
    let mut best_distance = f64::INFINITY;
    let mut best = position;
    for [cx, cy, cz, hx, hy, hz] in flat {
        if !(*cx - *hx < px && px < *cx + *hx && *cy - *hy < py && py < *cy + *hy && *cz - *hz < pz && pz < *cz + *hz) {
            continue;
        }
        let candidates = [
            ((*cy + *hy) - py, Vec3::new(px, *cy + *hy + POINT_SKIN, pz)),
            (py - (*cy - *hy), Vec3::new(px, *cy - *hy - POINT_SKIN, pz)),
            ((*cx + *hx) - px, Vec3::new(*cx + *hx + POINT_SKIN, py, pz)),
            (px - (*cx - *hx), Vec3::new(*cx - *hx - POINT_SKIN, py, pz)),
            ((*cz + *hz) - pz, Vec3::new(px, py, *cz + *hz + POINT_SKIN)),
            (pz - (*cz - *hz), Vec3::new(px, py, *cz - *hz - POINT_SKIN)),
        ];
        for (distance, position) in candidates {
            if distance < best_distance { best_distance = distance; best = position; }
        }
    }
    best
}

fn move_point_flat(px: f64, py: f64, pz: f64, axis: usize, amount: f64, flat: &[FlatBox]) -> (f64, bool) {
    if amount.abs() < 1e-12 {
        let start = [px, py, pz][axis];
        return (start, false);
    }
    let start = [px, py, pz][axis];
    let mut end = start + amount;
    let mut hit = false;
    for [cx, cy, cz, hx, hy, hz] in flat {
        let (low, high, deep) = match axis {
            0 => {
                if (py - cy).abs() > hy + POINT_SKIN || (pz - cz).abs() > hz + POINT_SKIN { continue; }
                (cx - hx, cx + hx, cy - hy < py && py < cy + hy && cz - hz < pz && pz < cz + hz)
            }
            1 => {
                if (px - cx).abs() > hx + POINT_SKIN || (pz - cz).abs() > hz + POINT_SKIN { continue; }
                (cy - hy, cy + hy, cx - hx < px && px < cx + hx && cz - hz < pz && pz < cz + hz)
            }
            _ => {
                if (px - cx).abs() > hx + POINT_SKIN || (py - cy).abs() > hy + POINT_SKIN { continue; }
                (cz - hz, cz + hz, cx - hx < px && px < cx + hx && cy - hy < py && py < cy + hy)
            }
        };
        if deep && low < start && start < high {
            let low_distance = start - low;
            let high_distance = high - start;
            if low_distance < high_distance { end = low - POINT_SKIN; }
            else if high_distance < low_distance { end = high + POINT_SKIN; }
            else if amount > 0.0 { end = low - POINT_SKIN; }
            else { end = high + POINT_SKIN; }
            hit = true;
        } else if amount > 0.0 {
            if end >= low - POINT_SKIN && start <= low + POINT_SKIN {
                end = end.min(low - POINT_SKIN);
                hit = true;
            }
        } else if end <= high + POINT_SKIN && start >= high - POINT_SKIN {
            end = end.max(high + POINT_SKIN);
            hit = true;
        }
    }
    (end, hit)
}

fn respond_axis(velocity: Vec3, axis: usize, restitution: f64) -> Vec3 {
    let mut components = velocity.as_array();
    let mut reflected = -components[axis] * restitution;
    if reflected.abs() < REST_SPEED { reflected = 0.0; }
    components[axis] = reflected;
    Vec3::new(components[0], components[1], components[2])
}

/// Owns emitters and live particles; deterministic under a fixed call order.
#[derive(Debug, Clone)]
pub struct ParticleSystem {
    pub emitters: BTreeMap<String, Emitter>,
    pub max_particles: usize,
    pub time: f64,
    pub particles: Vec<Particle>,
    emitted: u64,
}

impl Default for ParticleSystem {
    fn default() -> Self {
        Self { emitters: BTreeMap::new(), max_particles: 4096, time: 0.0, particles: Vec::new(), emitted: 0 }
    }
}

impl ParticleSystem {
    pub fn new(max_particles: usize) -> Result<Self> {
        if max_particles == 0 { return Err(KeystoneError::invalid("max_particles must be positive")); }
        Ok(Self { max_particles, ..Self::default() })
    }

    pub fn add(&mut self, emitter: Emitter) -> Result<()> {
        self.emitters.insert(emitter.name.clone(), emitter);
        Ok(())
    }

    /// Emit `count` particles immediately; returns the number actually added.
    pub fn burst(&mut self, emitter_name: &str, count: usize, origin: Option<Vec3>) -> Result<usize> {
        let emitter = self.emitters.get(emitter_name)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown emitter {emitter_name:?}")))?
            .clone();
        let mut added = 0;
        for _ in 0..count {
            if self.particles.len() >= self.max_particles { self.particles.remove(0); }
            self.particles.push(emitter.spawn(self.emitted, origin)?);
            self.emitted += 1;
            added += 1;
        }
        Ok(added)
    }

    /// Advance all particles by `dt`; returns the live count afterwards.
    pub fn step(
        &mut self, dt: f64, colliders: &[AABB], restitution: f64, friction: f64,
        kill_on_contact: bool,
    ) -> Result<usize> {
        if !dt.is_finite() || dt < 0.0 { return Err(KeystoneError::invalid("dt must be non-negative and finite")); }
        if !(0.0..=1.0).contains(&restitution) { return Err(KeystoneError::invalid("restitution must be within [0, 1]")); }
        if !(0.0..=1.0).contains(&friction) { return Err(KeystoneError::invalid("friction must be within [0, 1]")); }
        if !self.time.is_finite() || !(self.time + dt).is_finite() {
            return Err(KeystoneError::invalid("particle system time overflowed"));
        }
        self.time += dt;
        if colliders.is_empty() {
            return Ok(self.step_free(dt));
        }
        let flat: Vec<FlatBox> = colliders.iter().map(|box_| [
            box_.center.x, box_.center.y, box_.center.z,
            box_.half_extents.x, box_.half_extents.y, box_.half_extents.z,
        ]).collect();
        let legacy = restitution == 0.0 && friction == 0.0 && !kill_on_contact;
        let mut live = Vec::new();
        let previous = std::mem::take(&mut self.particles);
        for particle in previous {
            let age = particle.age + dt;
            if age >= particle.lifetime { continue; }
            let emitter = self.emitter_for(&particle);
            let gravity = emitter.map(|e| e.gravity).unwrap_or(Vec3::new(0.0, -2.0, 0.0));
            let drag = emitter.map(|e| e.drag).unwrap_or(0.0);
            let mut velocity = particle.velocity + gravity * dt;
            if drag > 0.0 {
                let keep = (1.0 - drag * dt).max(0.0);
                velocity = velocity * keep;
            }
            let (mut px, mut py, mut pz) = (particle.position.x, particle.position.y, particle.position.z);
            if velocity.x.abs() < 1e-12 && velocity.y.abs() < 1e-12 && velocity.z.abs() < 1e-12 {
                let ejected = depenetrate_static(Vec3::new(px, py, pz), &flat);
                (px, py, pz) = (ejected.x, ejected.y, ejected.z);
            }
            let (new_x, hit_x) = move_point_flat(px, py, pz, 0, velocity.x * dt, &flat);
            px = new_x;
            let (new_z, hit_z) = move_point_flat(px, py, pz, 2, velocity.z * dt, &flat);
            pz = new_z;
            let (new_y, hit_y) = move_point_flat(px, py, pz, 1, velocity.y * dt, &flat);
            py = new_y;
            if legacy {
                if hit_x { velocity.x = 0.0; }
                if hit_z { velocity.z = 0.0; }
                if hit_y { velocity.y = 0.0; }
            } else if hit_x || hit_y || hit_z {
                if kill_on_contact { continue; }
                if hit_x { velocity = respond_axis(velocity, 0, restitution); }
                if hit_z { velocity = respond_axis(velocity, 2, restitution); }
                if hit_y { velocity = respond_axis(velocity, 1, restitution); }
                if friction > 0.0 {
                    let grip = 1.0 - friction;
                    if !hit_x { velocity.x *= grip; }
                    if !hit_y { velocity.y *= grip; }
                    if !hit_z { velocity.z *= grip; }
                }
            }
            live.push(Particle::new(
                Vec3::new(px, py, pz), velocity, age, particle.lifetime,
                particle.size, particle.seed, particle.emitter,
            )?);
        }
        self.particles = live;
        Ok(self.particles.len())
    }

    fn step_free(&mut self, dt: f64) -> usize {
        let mut live = Vec::new();
        let previous = std::mem::take(&mut self.particles);
        for particle in previous {
            let age = particle.age + dt;
            if age >= particle.lifetime { continue; }
            let emitter = self.emitter_for(&particle);
            let gravity = emitter.map(|e| e.gravity).unwrap_or(Vec3::new(0.0, -2.0, 0.0));
            let drag = emitter.map(|e| e.drag).unwrap_or(0.0);
            let mut velocity = particle.velocity + gravity * dt;
            if drag > 0.0 { velocity = velocity * (1.0 - drag * dt).max(0.0); }
            let position = particle.position + velocity * dt;
            if let Ok(next) = Particle::new(position, velocity, age, particle.lifetime, particle.size, particle.seed, particle.emitter) {
                live.push(next);
            }
        }
        self.particles = live;
        self.particles.len()
    }

    fn emitter_for(&self, particle: &Particle) -> Option<&Emitter> {
        if !particle.emitter.is_empty() {
            if let Some(emitter) = self.emitters.get(&particle.emitter) { return Some(emitter); }
        }
        if self.emitters.len() == 1 { return self.emitters.values().next(); }
        None
    }

    pub fn alive_count(&self) -> usize { self.particles.len() }
    pub fn emitted_count(&self) -> u64 { self.emitted }
    pub fn clear(&mut self) { self.particles.clear(); }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "emitters": self.emitters.keys().collect::<Vec<_>>(),
            "alive": self.particles.len(),
            "emitted": self.emitted,
            "time": (self.time * 1e4).round() / 1e4,
            "max_particles": self.max_particles,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emitter_spawn_is_deterministic() {
        let emitter = Emitter::default();
        let a = emitter.spawn(0, None).unwrap();
        let b = emitter.spawn(0, None).unwrap();
        let c = emitter.spawn(1, None).unwrap();
        assert_eq!(a, b);
        assert_ne!(a.velocity, c.velocity);
        assert_eq!(a.position, Vec3::ZERO);
        assert_eq!(a.seed, 0);
        assert!(a.alive());
        assert!(Emitter::from_json(&emitter.to_json()).unwrap() == emitter);
    }

    #[test]
    fn system_burst_step_and_report() {
        let mut system = ParticleSystem::new(4).unwrap();
        system.add(Emitter::default()).unwrap();
        assert_eq!(system.burst("emitter", 3, Some(Vec3::UP)).unwrap(), 3);
        let before = system.particles[0].clone();
        let live = system.step(0.1, &[], 0.0, 0.0, false).unwrap();
        assert_eq!(live, 3);
        assert_ne!(system.particles[0].position, before.position);
        assert_eq!(system.report()["emitted"], 3);
        system.step(10.0, &[], 0.0, 0.0, false).unwrap();
        assert_eq!(system.alive_count(), 0);
    }

    #[test]
    fn collider_contact_stops_the_particle() {
        let mut emitter = Emitter::default();
        emitter.direction = Vec3::new(0.0, -1.0, 0.0);
        emitter.spread = 0.0;
        emitter.speed = 1.0;
        let mut system = ParticleSystem::new(8).unwrap();
        system.add(emitter).unwrap();
        system.burst("emitter", 1, Some(Vec3::new(0.0, 0.8, 0.0))).unwrap();
        let floor = AABB::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.5, 2.0)).unwrap();
        for _ in 0..5 { system.step(0.1, &[floor], 0.0, 0.0, false).unwrap(); }
        assert!(system.particles[0].position.y >= 0.5);
    }

    #[test]
    fn validation() {
        assert!(ParticleSystem::new(0).is_err());
        assert!(Emitter::new("", 1.0, 1.0, 1.0, 0.0, Vec3::UP, Vec3::ZERO, 0.0, 1.0, 0).is_err());
        let mut system = ParticleSystem::default();
        assert!(system.burst("missing", 1, None).is_err());
        assert!(system.step(-0.1, &[], 0.0, 0.0, false).is_err());
    }
}
