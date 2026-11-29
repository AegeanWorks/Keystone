//! Deterministic particle force fields with GPU-ready acceleration data.

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

/// Force field behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceKind {
    Attract,
    Repel,
    Vortex,
}

impl ForceKind {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Attract => "attract", Self::Repel => "repel", Self::Vortex => "vortex" }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "attract" => Ok(Self::Attract), "repel" => Ok(Self::Repel),
            "vortex" => Ok(Self::Vortex),
            other => Err(KeystoneError::invalid(format!("unknown force kind: {other}"))),
        }
    }

    pub fn code(&self) -> u32 {
        match self { Self::Attract => 0, Self::Repel => 1, Self::Vortex => 2 }
    }
}

/// One bounded force field.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleForceField {
    pub id: u32,
    pub center: Vec3,
    pub radius: f64,
    pub strength: f64,
    pub kind: ForceKind,
}

impl ParticleForceField {
    pub fn new(
        id: u32, center: Vec3, radius: f64, strength: f64, kind: ForceKind,
    ) -> Result<Self> {
        center.require_finite("force field center")?;
        if !radius.is_finite() || radius <= 0.0 || !strength.is_finite() {
            return Err(KeystoneError::invalid("force field needs finite radius and strength"));
        }
        Ok(Self { id, center, radius, strength, kind })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "center": self.center.as_array(), "radius": self.radius,
            "strength": self.strength, "kind": self.kind.as_str()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let center = value.get("center").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("force field center is required"))?;
        if center.len() != 3 { return Err(KeystoneError::invalid("force center needs three axes")); }
        let number = |index: usize| center[index].as_f64()
            .ok_or_else(|| KeystoneError::invalid("force center must be numeric"));
        Self::new(
            value.get("id").and_then(Value::as_u64).unwrap_or(0) as u32,
            Vec3::new(number(0)?, number(1)?, number(2)?),
            value.get("radius").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("force radius is required"))?,
            value.get("strength").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("force strength is required"))?,
            ForceKind::from_str(value.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("force kind is required"))?)?,
        )
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "kind": self.kind.as_str(), "strength": self.strength})
    }
}

/// Fixed-step force field runtime with replayable particle state.
#[derive(Debug, Clone, PartialEq)]
pub struct ForceFieldRuntime {
    fields: Vec<ParticleForceField>,
    position: Vec3,
    tick: u64,
}

impl ForceFieldRuntime {
    pub fn new(fields: Vec<ParticleForceField>) -> Result<Self> {
        if fields.is_empty() {
            return Err(KeystoneError::invalid("force runtime needs fields"));
        }
        Ok(Self { fields, position: Vec3::ZERO, tick: 0 })
    }

    pub fn fields(&self) -> &[ParticleForceField] { &self.fields }
    pub fn position(&self) -> Vec3 { self.position }

    pub fn acceleration(&self, position: Vec3) -> Vec3 {
        let mut total = Vec3::ZERO;
        for field in &self.fields {
            let delta = field.center - position;
            let distance = delta.length();
            if distance >= field.radius || distance < 1e-9 { continue; }
            let falloff = 1.0 - distance / field.radius;
            let direction = delta / distance;
            let vector = match field.kind {
                ForceKind::Attract => direction,
                ForceKind::Repel => direction * -1.0,
                ForceKind::Vortex => Vec3::UP.cross(direction).normalized(),
            };
            total = total + vector * (field.strength * falloff);
        }
        total
    }

    pub fn step(&mut self, origin: Vec3, dt: f64) -> Result<Value> {
        origin.require_finite("force origin")?;
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("force step must be positive and finite"));
        }
        self.position = origin + self.acceleration(origin) * dt;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "fields": self.fields.iter().map(|field| field.to_json()).collect::<Vec<_>>(),
            "position": self.position.as_array(), "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let fields = value.get("fields").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("force fields must be an array"))?
            .iter().map(ParticleForceField::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(fields)?;
        if let Some(position) = value.get("position").and_then(Value::as_array) {
            if position.len() != 3 { return Err(KeystoneError::invalid("force position needs three axes")); }
            let number = |index: usize| position[index].as_f64()
                .ok_or_else(|| KeystoneError::invalid("force position must be numeric"));
            runtime.position = Vec3::new(number(0)?, number(1)?, number(2)?);
        }
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "tick": self.tick, "fields": self.fields.len(),
            "position": self.position.as_array()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_bad_step() {
        let mut runtime = ForceFieldRuntime::new(vec![ParticleForceField::new(
            1, Vec3::ZERO, 4.0, 1.0, ForceKind::Attract).unwrap()]).unwrap();
        assert!(runtime.step(Vec3::ZERO, 0.0).is_err());
    }

    #[test]
    fn fields_reject_zero_radius() {
        assert!(ParticleForceField::new(1, Vec3::ZERO, 0.0, 1.0, ForceKind::Attract).is_err());
    }
}
