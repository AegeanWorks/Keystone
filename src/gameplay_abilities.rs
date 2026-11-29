//! Deterministic gameplay abilities with cooldowns, resources and timed effects.

use crate::error::{KeystoneError, Result};
use crate::gui_widgets::{GuiFrame, GuiKind, GuiWidget};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Effect categories applied by an ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    Damage,
    Heal,
    Buff,
    Debuff,
}

impl EffectKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Damage => "damage", Self::Heal => "heal",
            Self::Buff => "buff", Self::Debuff => "debuff",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "damage" => Ok(Self::Damage), "heal" => Ok(Self::Heal),
            "buff" => Ok(Self::Buff), "debuff" => Ok(Self::Debuff),
            other => Err(KeystoneError::invalid(format!("unknown effect kind: {other}"))),
        }
    }

    pub fn attribute(&self) -> &'static str {
        match self { Self::Damage | Self::Heal => "health", Self::Buff | Self::Debuff => "power" }
    }
}

/// One authored effect with magnitude and remaining duration at cast time.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectSpec {
    pub kind: EffectKind,
    pub magnitude: f64,
    pub duration: f64,
}

impl EffectSpec {
    pub fn new(kind: EffectKind, magnitude: f64, duration: f64) -> Result<Self> {
        if !magnitude.is_finite() || !duration.is_finite() || duration < 0.0 {
            return Err(KeystoneError::invalid("effect needs finite magnitude and duration"));
        }
        Ok(Self { kind, magnitude, duration })
    }

    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind.as_str(), "magnitude": self.magnitude,
            "duration": self.duration})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            EffectKind::from_str(value.get("kind").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("effect needs a kind"))?)?,
            value.get("magnitude").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("effect needs a magnitude"))?,
            value.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
        )
    }
}

/// Serializable ability definition with cost and effects.
#[derive(Debug, Clone, PartialEq)]
pub struct AbilityDefinition {
    pub id: String,
    pub name: String,
    pub cooldown: f64,
    pub cost: f64,
    pub effects: Vec<EffectSpec>,
}

impl AbilityDefinition {
    pub fn new(
        id: &str, name: &str, cooldown: f64, cost: f64, effects: Vec<EffectSpec>,
    ) -> Result<Self> {
        if id.trim().is_empty() || name.trim().is_empty()
            || !cooldown.is_finite() || cooldown < 0.0
            || !cost.is_finite() || cost < 0.0 {
            return Err(KeystoneError::invalid("ability needs id, name and finite costs"));
        }
        Ok(Self { id: id.to_string(), name: name.to_string(), cooldown, cost, effects })
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "cooldown": self.cooldown,
            "cost": self.cost,
            "effects": self.effects.iter().map(|effect| effect.to_json()).collect::<Vec<_>>()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let effects = value.get("effects").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("ability effects must be an array"))?
            .iter().map(EffectSpec::from_json).collect::<Result<Vec<_>>>()?;
        Self::new(
            value.get("id").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("ability needs an id"))?,
            value.get("name").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("ability needs a name"))?,
            value.get("cooldown").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("ability needs a cooldown"))?,
            value.get("cost").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("ability needs a cost"))?,
            effects,
        )
    }

    pub fn report(&self) -> Value {
        json!({"id": self.id, "name": self.name, "effects": self.effects.len()})
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ActiveEffect {
    ability: String,
    attribute: String,
    delta: f64,
    remaining: f64,
}

/// Fixed-step ability state with cooldowns, resources and active effects.
#[derive(Debug, Clone, PartialEq)]
pub struct AbilityRuntime {
    definitions: BTreeMap<String, AbilityDefinition>,
    cooldowns: BTreeMap<String, f64>,
    attributes: BTreeMap<String, f64>,
    active: Vec<ActiveEffect>,
    tick: u64,
    events: Vec<String>,
}

impl AbilityRuntime {
    pub fn new(definitions: Vec<AbilityDefinition>) -> Result<Self> {
        if definitions.is_empty() {
            return Err(KeystoneError::invalid("ability runtime needs a definition"));
        }
        let mut table = BTreeMap::new();
        for definition in definitions {
            if table.contains_key(&definition.id) {
                return Err(KeystoneError::invalid("ability id already exists"));
            }
            table.insert(definition.id.clone(), definition);
        }
        let mut attributes = BTreeMap::new();
        attributes.insert("health".to_string(), 100.0);
        attributes.insert("mana".to_string(), 100.0);
        attributes.insert("power".to_string(), 0.0);
        Ok(Self { definitions: table, cooldowns: BTreeMap::new(), attributes,
            active: Vec::new(), tick: 0, events: Vec::new() })
    }

    pub fn attributes(&self) -> &BTreeMap<String, f64> { &self.attributes }

    pub fn cast(&mut self, id: &str) -> Result<Value> {
        let definition = self.definitions.get(id)
            .ok_or_else(|| KeystoneError::invalid("ability does not exist"))?
            .clone();
        let remaining = self.cooldowns.get(id).copied().unwrap_or(0.0);
        if remaining > 0.0 {
            return Err(KeystoneError::invalid("ability is on cooldown"));
        }
        let mana = self.attributes.get("mana").copied().unwrap_or(0.0);
        if mana < definition.cost {
            return Err(KeystoneError::invalid("not enough resource to cast"));
        }
        self.attributes.insert("mana".to_string(), mana - definition.cost);
        self.cooldowns.insert(id.to_string(), definition.cooldown);
        let mut events = Vec::new();
        for effect in &definition.effects {
            let attribute = effect.kind.attribute().to_string();
            let delta = match effect.kind {
                EffectKind::Damage | EffectKind::Debuff => -effect.magnitude,
                EffectKind::Heal | EffectKind::Buff => effect.magnitude,
            };
            let current = self.attributes.get(&attribute).copied().unwrap_or(0.0);
            self.attributes.insert(attribute.clone(), current + delta);
            if effect.duration > 0.0 {
                self.active.push(ActiveEffect {
                    ability: id.to_string(), attribute: attribute.clone(),
                    delta, remaining: effect.duration,
                });
            }
            events.push(format!("{}:{}:{}", id, effect.kind.as_str(), attribute));
        }
        self.events.extend(events);
        Ok(self.report())
    }

    /// Advance cooldowns and expire timed effects by one fixed step.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("ability step must be positive and finite"));
        }
        for remaining in self.cooldowns.values_mut() {
            *remaining = (*remaining - dt).max(0.0);
        }
        let mut expired = Vec::new();
        for effect in &mut self.active {
            effect.remaining -= dt;
            if effect.remaining <= 0.0 {
                let current = self.attributes.get(&effect.attribute).copied().unwrap_or(0.0);
                self.attributes.insert(effect.attribute.clone(), current - effect.delta);
                expired.push(effect.ability.clone());
            }
        }
        self.active.retain(|effect| effect.remaining > 0.0);
        for ability in expired { self.events.push(format!("{}:expired", ability)); }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "definitions": self.definitions.values().map(|definition| definition.to_json())
                .collect::<Vec<_>>(),
            "cooldowns": self.cooldowns, "attributes": self.attributes,
            "active": self.active.iter().map(|effect| json!({
                "ability": effect.ability, "attribute": effect.attribute,
                "delta": effect.delta, "remaining": effect.remaining,
            })).collect::<Vec<_>>(),
            "tick": self.tick, "events": self.events,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let definitions = value.get("definitions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("ability definitions must be an array"))?
            .iter().map(AbilityDefinition::from_json).collect::<Result<Vec<_>>>()?;
        let mut runtime = Self::new(definitions)?;
        runtime.attributes.clear();
        if let Some(attributes) = value.get("attributes").and_then(Value::as_object) {
            for (key, attribute) in attributes {
                runtime.attributes.insert(key.clone(), attribute.as_f64()
                    .ok_or_else(|| KeystoneError::invalid("attribute must be numeric"))?);
            }
        }
        runtime.cooldowns = value.get("cooldowns").and_then(Value::as_object)
            .map(|entries| entries.iter().filter_map(|(key, entry)| entry.as_f64()
                .map(|value| (key.clone(), value))).collect()).unwrap_or_default();
        runtime.tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        runtime.events = value.get("events").and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()).unwrap_or_default();
        if let Some(active) = value.get("active").and_then(Value::as_array) {
            for entry in active {
                runtime.active.push(ActiveEffect {
                    ability: entry.get("ability").and_then(Value::as_str).unwrap_or("").to_string(),
                    attribute: entry.get("attribute").and_then(Value::as_str).unwrap_or("").to_string(),
                    delta: entry.get("delta").and_then(Value::as_f64).unwrap_or(0.0),
                    remaining: entry.get("remaining").and_then(Value::as_f64).unwrap_or(0.0),
                });
            }
        }
        Ok(runtime)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "tick": self.tick, "attributes": self.attributes,
            "cooldowns": self.cooldowns.len(), "active": self.active.len(),
            "definitions": self.definitions.len(), "events": self.events,
        })
    }
}

/// Reversible editor for ability definitions and their effects.
#[derive(Debug, Clone, PartialEq)]
pub struct AbilityEditor {
    definitions: BTreeMap<String, AbilityDefinition>,
    history: Vec<BTreeMap<String, AbilityDefinition>>,
    redo: Vec<BTreeMap<String, AbilityDefinition>>,
}

impl AbilityEditor {
    pub fn new(definitions: Vec<AbilityDefinition>) -> Result<Self> {
        let mut runtime = AbilityRuntime::new(definitions)?;
        Ok(Self { definitions: std::mem::take(&mut runtime.definitions),
            history: Vec::new(), redo: Vec::new() })
    }

    fn record(&mut self) {
        self.history.push(self.definitions.clone());
        self.redo.clear();
    }

    pub fn add_definition(&mut self, definition: AbilityDefinition) -> Result<()> {
        if self.definitions.contains_key(&definition.id) {
            return Err(KeystoneError::invalid("ability id already exists"));
        }
        self.record();
        self.definitions.insert(definition.id.clone(), definition);
        Ok(())
    }

    pub fn add_effect(&mut self, id: &str, effect: EffectSpec) -> Result<()> {
        self.record();
        let Some(definition) = self.definitions.get_mut(id) else {
            self.history.pop();
            return Err(KeystoneError::invalid("ability does not exist"));
        };
        definition.effects.push(effect);
        Ok(())
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.history.pop().ok_or_else(|| KeystoneError::invalid("no ability undo"))?;
        self.redo.push(self.definitions.clone());
        self.definitions = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("no ability redo"))?;
        self.history.push(self.definitions.clone());
        self.definitions = next;
        Ok(())
    }

    pub fn to_gui_frame(&self, width: f64, height: f64) -> Result<GuiFrame> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(KeystoneError::invalid("ability GUI dimensions must be positive"));
        }
        let mut widgets = Vec::new();
        for (index, definition) in self.definitions.values().enumerate() {
            let x = (20.0 + index as f64 * 180.0).clamp(0.0, (width - 160.0).max(0.0));
            let y = 20.0_f64.min((height - 36.0).max(0.0));
            let widget = GuiWidget {
                index: widgets.len(), kind: GuiKind::ScriptNode,
                label: definition.name.clone(), value: definition.id.clone(),
                rect: [x, y, 160.0, 36.0], color: [90, 120, 160],
            };
            widgets.push(widget);
            for (effect_index, effect) in definition.effects.iter().enumerate() {
                widgets.push(GuiWidget {
                    index: widgets.len(), kind: GuiKind::ScriptNode,
                    label: effect.kind.as_str().to_string(),
                    value: format!("{}:{}", effect.magnitude, effect.duration),
                    rect: [x, (60.0 + effect_index as f64 * 36.0)
                        .min((height - 32.0).max(0.0)), 160.0, 32.0],
                    color: [70, 140, 100],
                });
            }
        }
        Ok(GuiFrame { widgets })
    }

    pub fn report(&self) -> Value {
        json!({
            "definitions": self.definitions.len(),
            "effects": self.definitions.values().map(|definition| definition.effects.len())
                .sum::<usize>(),
            "undo_depth": self.history.len(), "redo_depth": self.redo.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_kinds_round_trip() {
        for kind in [EffectKind::Damage, EffectKind::Heal, EffectKind::Buff, EffectKind::Debuff] {
            assert_eq!(EffectKind::from_str(kind.as_str()).unwrap(), kind);
        }
    }

    #[test]
    fn editor_rejects_unknown_ability() {
        let mut editor = AbilityEditor::new(vec![AbilityDefinition::new(
            "a", "A", 1.0, 0.0, vec![]).unwrap()]).unwrap();
        assert!(editor.add_effect("missing",
            EffectSpec::new(EffectKind::Damage, 1.0, 0.0).unwrap()).is_err());
    }
}
