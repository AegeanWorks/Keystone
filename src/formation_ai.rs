//! Deterministic, CPU-only formation assignment with replayable events.
//!
//! Slots are leader-relative anchors; agents are greedily matched to rotated
//! slot targets on a fixed step. Settings, slots, agents, assignments and
//! events are plain JSON values, so a snapshot replays bit-for-bit. Every
//! mutation validates before it touches state and the module has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const SCHEMA_VERSION: u32 = 1;

/// A fixed, leader-relative formation anchor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormationSlot {
    pub id: u32,
    pub offset_x: f64,
    pub offset_z: f64,
}

impl FormationSlot {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "offset_x": self.offset_x, "offset_z": self.offset_z,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("formation slot needs a valid id"))? as u32;
        let offset_x = value.get("offset_x").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("formation slot needs offset_x"))?;
        let offset_z = value.get("offset_z").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("formation slot needs offset_z"))?;
        Ok(Self { id, offset_x, offset_z })
    }
}

/// Validated formation configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct FormationSettings {
    pub max_agents: usize,
    pub slot_capacity: usize,
    pub spacing: f64,
    pub hysteresis: f64,
}

impl FormationSettings {
    pub fn new(max_agents: usize, slot_capacity: usize, spacing: f64, hysteresis: f64) -> Result<Self> {
        if max_agents == 0 || slot_capacity == 0 {
            return Err(KeystoneError::invalid(
                "formation settings need a positive max_agents and slot_capacity"));
        }
        if !spacing.is_finite() || spacing <= 0.0 {
            return Err(KeystoneError::invalid("formation spacing must be finite and positive"));
        }
        if !hysteresis.is_finite() || hysteresis < 0.0 {
            return Err(KeystoneError::invalid("formation hysteresis must be finite and non-negative"));
        }
        Ok(Self { max_agents, slot_capacity, spacing, hysteresis })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_agents": self.max_agents,
            "slot_capacity": self.slot_capacity,
            "spacing": self.spacing,
            "hysteresis": self.hysteresis,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_agents = value.get("max_agents").and_then(Value::as_u64).unwrap_or(0) as usize;
        let slot_capacity = value.get("slot_capacity").and_then(Value::as_u64).unwrap_or(0) as usize;
        let spacing = value.get("spacing").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let hysteresis = value.get("hysteresis").and_then(Value::as_f64).unwrap_or(0.0);
        Self::new(max_agents, slot_capacity, spacing, hysteresis)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_agents": self.max_agents,
            "slot_capacity": self.slot_capacity,
            "spacing": self.spacing,
        })
    }
}

/// One agent position in the formation's local frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FormationAgent {
    pub id: u32,
    pub x: f64,
    pub z: f64,
}

impl FormationAgent {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "x": self.x, "z": self.z})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("formation agent needs a valid id"))? as u32;
        let x = value.get("x").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("formation agent needs x"))?;
        let z = value.get("z").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("formation agent needs z"))?;
        Ok(Self { id, x, z })
    }
}

/// A recorded change of assignment, emitted once per changed agent and step.
#[derive(Debug, Clone, PartialEq)]
pub struct FormationEvent {
    pub tick: u64,
    pub agent: u32,
    pub slot: u32,
    pub target_x: f64,
    pub target_z: f64,
}

impl FormationEvent {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick, "agent": self.agent, "slot": self.slot,
            "target_x": self.target_x, "target_z": self.target_z,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("formation event needs a tick"))?;
        let agent = value.get("agent").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("formation event needs an agent"))? as u32;
        let slot = value.get("slot").and_then(Value::as_u64)
            .filter(|n| *n <= u32::MAX as u64)
            .ok_or_else(|| KeystoneError::invalid("formation event needs a slot"))? as u32;
        let target_x = value.get("target_x").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("formation event needs target_x"))?;
        let target_z = value.get("target_z").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("formation event needs target_z"))?;
        Ok(Self { tick, agent, slot, target_x, target_z })
    }
}

/// Deterministic assignment state owned entirely in memory.
#[derive(Debug, Clone, PartialEq)]
pub struct FormationRuntime {
    settings: FormationSettings,
    slots: Vec<FormationSlot>,
    agents: Vec<FormationAgent>,
    assignments: Vec<(u32, u32)>,
    events: Vec<FormationEvent>,
    tick: u64,
}

impl FormationRuntime {
    pub fn new(settings: FormationSettings) -> Self {
        Self {
            settings,
            slots: Vec::new(),
            agents: Vec::new(),
            assignments: Vec::new(),
            events: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &FormationSettings { &self.settings }
    pub fn slots(&self) -> &[FormationSlot] { &self.slots }
    pub fn agents(&self) -> &[FormationAgent] { &self.agents }
    pub fn assignments(&self) -> &[(u32, u32)] { &self.assignments }
    pub fn events(&self) -> &[FormationEvent] { &self.events }
    pub fn tick(&self) -> u64 { self.tick }

    /// Add a validated slot without exceeding the configured capacity.
    pub fn add_slot(&mut self, slot: FormationSlot) -> Result<()> {
        if !slot.offset_x.is_finite() || !slot.offset_z.is_finite() {
            return Err(KeystoneError::invalid("formation slot offsets must be finite"));
        }
        if self.slots.len() >= self.settings.slot_capacity {
            return Err(KeystoneError::invalid("formation slot capacity exceeded"));
        }
        if self.slots.iter().any(|existing| existing.id == slot.id) {
            return Err(KeystoneError::invalid(
                format!("duplicate formation slot id {}", slot.id)));
        }
        if self.slots.iter().any(|existing| {
            existing.offset_x == slot.offset_x && existing.offset_z == slot.offset_z
        }) {
            return Err(KeystoneError::invalid("duplicate formation slot offset"));
        }
        self.slots.push(slot);
        Ok(())
    }

    /// Replace the agent list, validating it and normalising id order.
    pub fn set_agents(&mut self, mut agents: Vec<FormationAgent>) -> Result<()> {
        if agents.len() > self.settings.max_agents {
            return Err(KeystoneError::invalid("formation agent count exceeds max_agents"));
        }
        if agents.iter().any(|agent| !agent.x.is_finite() || !agent.z.is_finite()) {
            return Err(KeystoneError::invalid("formation agent coordinates must be finite"));
        }
        let mut ids = agents.iter().map(|agent| agent.id).collect::<Vec<_>>();
        ids.sort_unstable();
        if ids.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(KeystoneError::invalid("duplicate formation agent id"));
        }
        agents.sort_by_key(|agent| agent.id);
        self.agents = agents;
        self.assignments.clear();
        Ok(())
    }

    /// Rotate slot offsets into world space, greedily assign, honour hysteresis.
    pub fn step(&mut self, leader_x: f64, leader_z: f64, heading: f64) -> Result<Value> {
        if !leader_x.is_finite() || !leader_z.is_finite() || !heading.is_finite() {
            return Err(KeystoneError::invalid("formation step inputs must be finite"));
        }
        let cos_h = heading.cos();
        let sin_h = heading.sin();
        let previous = self.assignments.clone();
        let mut used = vec![false; self.slots.len()];
        let mut assignments = Vec::with_capacity(self.agents.len());
        let mut emitted = Vec::new();
        self.tick += 1;
        let tick = self.tick;

        for agent in &self.agents {
            // Candidate is (cost, slot id, slot index, target_x, target_z); the
            // id tie-break makes ties stable regardless of insertion order.
            let mut best: Option<(f64, u32, usize, f64, f64)> = None;
            for (index, slot) in self.slots.iter().enumerate() {
                if used[index] {
                    continue;
                }
                let tx = leader_x + cos_h * slot.offset_x - sin_h * slot.offset_z;
                let tz = leader_z + sin_h * slot.offset_x + cos_h * slot.offset_z;
                let dx = agent.x - tx;
                let dz = agent.z - tz;
                let cost = dx * dx + dz * dz;
                let candidate = (cost, slot.id, index, tx, tz);
                if best.map_or(true, |current| candidate < current) {
                    best = Some(candidate);
                }
            }

            let prior_slot = previous.iter()
                .find(|(agent_id, _)| *agent_id == agent.id)
                .map(|(_, slot_id)| *slot_id);
            let prior = prior_slot.and_then(|slot_id| {
                self.slots.iter().enumerate()
                    .find(|(_, slot)| slot.id == slot_id)
                    .map(|(index, slot)| (index, slot))
            });

            let chosen = match (best, prior) {
                (None, _) => None,
                (Some((best_cost, best_id, best_index, best_tx, best_tz)), Some((prior_index, prior))) => {
                    if used[prior_index] {
                        used[best_index] = true;
                        Some((best_id, best_tx, best_tz))
                    } else {
                        let tx = leader_x + cos_h * prior.offset_x - sin_h * prior.offset_z;
                        let tz = leader_z + sin_h * prior.offset_x + cos_h * prior.offset_z;
                        let dx = agent.x - tx;
                        let dz = agent.z - tz;
                        let cost = dx * dx + dz * dz;
                        if cost <= best_cost + self.settings.hysteresis {
                            used[prior_index] = true;
                            Some((prior.id, tx, tz))
                        } else {
                            used[best_index] = true;
                            Some((best_id, best_tx, best_tz))
                        }
                    }
                }
                (Some((_, best_id, best_index, best_tx, best_tz)), None) => {
                    used[best_index] = true;
                    Some((best_id, best_tx, best_tz))
                }
            };

            if let Some((slot_id, target_x, target_z)) = chosen {
                assignments.push((agent.id, slot_id));
                if prior_slot != Some(slot_id) {
                    emitted.push(FormationEvent {
                        tick,
                        agent: agent.id,
                        slot: slot_id,
                        target_x,
                        target_z,
                    });
                }
            }
        }

        self.assignments = assignments;
        self.events.extend(emitted);
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "agents": self.agents.len(),
            "slots": self.slots.len(),
            "events": self.events.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "slots": self.slots.iter().map(FormationSlot::to_json).collect::<Vec<_>>(),
            "agents": self.agents.iter().map(FormationAgent::to_json).collect::<Vec<_>>(),
            "assignments": self.assignments,
            "events": self.events.iter().map(FormationEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim, including assignments and event history.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("formation snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported formation snapshot schema"));
        }
        let settings = FormationSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("formation snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let slots = value.get("slots").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("formation slots must be an array"))?;
        for entry in slots {
            runtime.add_slot(FormationSlot::from_json(entry)?)?;
        }

        let agents = value.get("agents").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("formation agents must be an array"))?;
        let agents = agents.iter().map(FormationAgent::from_json)
            .collect::<Result<Vec<_>>>()?;
        runtime.set_agents(agents)?;

        let assignments = value.get("assignments").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("formation assignments must be an array"))?;
        let mut restored = Vec::with_capacity(assignments.len());
        for entry in assignments {
            let pair = entry.as_array()
                .ok_or_else(|| KeystoneError::invalid("formation assignment must be a pair"))?;
            let agent = pair.first().and_then(Value::as_u64)
                .filter(|n| *n <= u32::MAX as u64)
                .ok_or_else(|| KeystoneError::invalid("formation assignment agent is invalid"))? as u32;
            let slot = pair.get(1).and_then(Value::as_u64)
                .filter(|n| *n <= u32::MAX as u64)
                .ok_or_else(|| KeystoneError::invalid("formation assignment slot is invalid"))? as u32;
            if !runtime.agents.iter().any(|candidate| candidate.id == agent)
                || !runtime.slots.iter().any(|candidate| candidate.id == slot) {
                return Err(KeystoneError::invalid(
                    "formation assignment references an unknown id"));
            }
            restored.push((agent, slot));
        }
        runtime.assignments = restored;

        let events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("formation events must be an array"))?;
        runtime.events = events.iter().map(FormationEvent::from_json)
            .collect::<Result<Vec<_>>>()?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("formation snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(FormationSettings::new(0, 8, 1.0, 0.0).is_err());
        assert!(FormationSettings::new(8, 0, 1.0, 0.0).is_err());
        assert!(FormationSettings::new(8, 8, 0.0, 0.0).is_err());
        assert!(FormationSettings::new(8, 8, f64::NAN, 0.0).is_err());
        assert!(FormationSettings::new(8, 8, 1.0, -1.0).is_err());
        assert!(FormationSettings::new(8, 8, 1.0, 0.0).is_ok());
    }

    #[test]
    fn rotation_is_deterministic() {
        let settings = FormationSettings::new(4, 4, 1.0, 0.0).unwrap();
        let mut first = FormationRuntime::new(settings.clone());
        let mut replay = FormationRuntime::new(settings);
        for runtime in [&mut first, &mut replay] {
            runtime.add_slot(FormationSlot { id: 0, offset_x: 1.0, offset_z: 0.0 }).unwrap();
            runtime.add_slot(FormationSlot { id: 1, offset_x: -1.0, offset_z: 0.0 }).unwrap();
            runtime.set_agents(vec![
                FormationAgent { id: 1, x: 0.0, z: 1.0 },
                FormationAgent { id: 2, x: 0.0, z: -1.0 },
            ]).unwrap();
        }
        let report = first.step(0.0, 0.0, FRAC_PI_2).unwrap();
        assert_eq!(report, replay.step(0.0, 0.0, FRAC_PI_2).unwrap());
        assert_eq!(first.events(), replay.events());
        assert_eq!(first.assignments(), replay.assignments());
        assert_eq!(first.assignments(), &[(1, 0), (2, 1)]);
        assert!(first.events().iter().any(|event| event.agent == 1
            && event.target_x.abs() < 1e-12 && (event.target_z - 1.0).abs() < 1e-12));
        assert!(first.events().iter().any(|event| event.agent == 2
            && event.target_x.abs() < 1e-12 && (event.target_z + 1.0).abs() < 1e-12));
    }
}
