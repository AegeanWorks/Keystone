//! Deterministic quest log with replayable objectives and events (CPU-only).
//!
//! Quests are keyed by string id in a BTreeMap, objectives are sorted by id and
//! progress accumulates in a per-quest BTreeMap, so the same input stream
//! replays byte-for-byte in reports and JSON snapshots. The module is pure
//! in-memory state and has no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// Lifecycle state of a quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestState {
    Inactive,
    Active,
    Completed,
    Failed,
}

impl QuestState {
    /// Stable wire name used by snapshots and reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    /// Parse a wire name, rejecting anything unknown.
    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "inactive" => Ok(Self::Inactive),
            "active" => Ok(Self::Active),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            other => Err(KeystoneError::invalid(format!("unknown quest state: {other}"))),
        }
    }
}

/// One counted objective; several objectives may share a counter.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestObjective {
    pub id: String,
    pub counter: String,
    pub target: u64,
}

impl QuestObjective {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "counter": self.counter, "target": self.target })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest objective needs an id"))?;
        let counter = value.get("counter").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest objective needs a counter"))?;
        let target = value.get("target").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("quest objective needs a target"))?;
        if id.trim().is_empty() || counter.trim().is_empty() {
            return Err(KeystoneError::invalid(
                "quest objective needs a non-blank id and counter"));
        }
        Ok(Self { id: id.to_string(), counter: counter.to_string(), target })
    }
}

/// An authored quest together with its mutable lifecycle state.
#[derive(Debug, Clone, PartialEq)]
pub struct Quest {
    pub id: String,
    pub name: String,
    pub objectives: Vec<QuestObjective>,
    pub state: QuestState,
}

impl Quest {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "objectives": self.objectives.iter().map(QuestObjective::to_json)
                .collect::<Vec<_>>(),
            "state": self.state.as_str(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest needs an id"))?;
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest needs a name"))?;
        let state = value.get("state").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest needs a state"))?;
        let objectives = value.get("objectives").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("quest objectives must be an array"))?
            .iter().map(QuestObjective::from_json).collect::<Result<Vec<_>>>()?;
        if id.trim().is_empty() || name.trim().is_empty() || objectives.is_empty() {
            return Err(KeystoneError::invalid(
                "quest needs a non-blank id, a name and at least one objective"));
        }
        Ok(Self {
            id: id.to_string(),
            name: name.to_string(),
            objectives,
            state: QuestState::from_str(state)?,
        })
    }
}

/// Validated limits used at construction time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestSettings {
    pub max_quests: usize,
    pub max_events: usize,
}

impl QuestSettings {
    pub fn new(max_quests: usize, max_events: usize) -> Result<Self> {
        if max_quests == 0 || max_events == 0 {
            return Err(KeystoneError::invalid(
                "quest log needs non-zero max_quests and max_events"));
        }
        Ok(Self { max_quests, max_events })
    }

    pub fn to_json(&self) -> Value {
        json!({ "max_quests": self.max_quests, "max_events": self.max_events })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let integer = |key: &str| {
            let raw = value.get(key).and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid(
                    format!("quest settings need integer {key}")))?;
            usize::try_from(raw).map_err(|_| KeystoneError::invalid(
                format!("quest settings {key} is out of range")))
        };
        Self::new(integer("max_quests")?, integer("max_events")?)
    }

    pub fn report(&self) -> Value {
        json!({ "max_quests": self.max_quests, "max_events": self.max_events })
    }
}

/// One lifecycle transition recorded at the tick when it happened.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestEvent {
    pub tick: u64,
    pub quest: String,
    pub kind: String,
}

impl QuestEvent {
    pub fn to_json(&self) -> Value {
        json!({ "tick": self.tick, "quest": self.quest, "kind": self.kind })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("quest event needs a tick"))?;
        let quest = value.get("quest").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest event needs a quest"))?;
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("quest event needs a kind"))?;
        if quest.trim().is_empty() || kind.trim().is_empty() {
            return Err(KeystoneError::invalid(
                "quest event needs a non-blank quest and kind"));
        }
        Ok(Self { tick, quest: quest.to_string(), kind: kind.to_string() })
    }
}

/// Fixed-capacity quest runtime with deterministic progress and events.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestRuntime {
    settings: QuestSettings,
    quests: BTreeMap<String, Quest>,
    events: Vec<QuestEvent>,
    progress: BTreeMap<String, BTreeMap<String, u64>>,
    tick: u64,
}

impl QuestRuntime {
    pub fn new(settings: QuestSettings) -> Self {
        Self {
            settings,
            quests: BTreeMap::new(),
            events: Vec::new(),
            progress: BTreeMap::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &QuestSettings { &self.settings }
    pub fn quests(&self) -> &BTreeMap<String, Quest> { &self.quests }
    pub fn events(&self) -> &[QuestEvent] { &self.events }

    /// Append an event, dropping the oldest one when the configured event
    /// capacity is reached. The log stays bounded without failing a transition.
    fn push_event(&mut self, quest: &str, kind: &str) {
        if self.events.len() >= self.settings.max_events {
            self.events.remove(0);
        }
        self.events.push(QuestEvent {
            tick: self.tick,
            quest: quest.to_string(),
            kind: kind.to_string(),
        });
    }

    /// Register a quest. Validation happens before insertion and objectives
    /// are sorted by id so replay order is independent of authoring order.
    pub fn add_quest(&mut self, quest: Quest) -> Result<()> {
        if quest.id.trim().is_empty() {
            return Err(KeystoneError::invalid("quest id must be non-blank"));
        }
        if quest.objectives.is_empty() {
            return Err(KeystoneError::invalid("quest needs at least one objective"));
        }
        if quest.objectives.iter().any(|objective| {
            objective.id.trim().is_empty() || objective.counter.trim().is_empty()
        }) {
            return Err(KeystoneError::invalid(
                "quest objective needs a non-blank id and counter"));
        }
        if self.quests.contains_key(&quest.id) {
            return Err(KeystoneError::invalid(
                format!("quest {} already exists", quest.id)));
        }
        if self.quests.len() >= self.settings.max_quests {
            return Err(KeystoneError::state("quest capacity reached"));
        }
        let mut quest = quest;
        quest.objectives.sort_by(|left, right| left.id.cmp(&right.id));
        self.quests.insert(quest.id.clone(), quest);
        Ok(())
    }

    /// Activate an inactive quest, emitting a started event.
    pub fn start(&mut self, id: &str) -> Result<()> {
        let state = self.quests.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("quest {id} does not exist")))?
            .state;
        if state != QuestState::Inactive {
            return Err(KeystoneError::state(format!(
                "quest {id} is {} and cannot start", state.as_str())));
        }
        self.quests.get_mut(id).expect("quest id came from the map").state = QuestState::Active;
        self.push_event(id, "started");
        Ok(())
    }

    /// Accumulate progress for every objective of every active quest that
    /// counts the given counter. Quests are visited in id order, and a quest
    /// that meets all its targets is completed exactly once with a completed
    /// event.
    pub fn progress(&mut self, counter: &str, amount: u64) -> Result<()> {
        let ids = self.quests.keys().cloned().collect::<Vec<_>>();
        for id in ids {
            let matching = match self.quests.get(&id) {
                Some(quest) if quest.state == QuestState::Active => quest.objectives.iter()
                    .filter(|objective| objective.counter == counter)
                    .map(|objective| objective.id.clone())
                    .collect::<Vec<_>>(),
                _ => continue,
            };
            if matching.is_empty() {
                continue;
            }
            {
                let counters = self.progress.entry(id.clone()).or_default();
                for objective_id in matching {
                    let value = counters.entry(objective_id).or_insert(0);
                    *value = value.saturating_add(amount);
                }
            }
            let complete = {
                let counters = &self.progress[&id];
                let quest = &self.quests[&id];
                quest.objectives.iter().all(|objective| {
                    counters.get(&objective.id).copied().unwrap_or(0) >= objective.target
                })
            };
            if complete {
                self.quests.get_mut(&id).expect("quest id came from the map").state =
                    QuestState::Completed;
                self.push_event(&id, "completed");
            }
        }
        Ok(())
    }

    /// Fail an active quest, emitting a failed event.
    pub fn fail(&mut self, id: &str) -> Result<()> {
        let state = self.quests.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("quest {id} does not exist")))?
            .state;
        if state != QuestState::Active {
            return Err(KeystoneError::state(format!(
                "quest {id} is {} and cannot fail", state.as_str())));
        }
        self.quests.get_mut(id).expect("quest id came from the map").state = QuestState::Failed;
        self.push_event(id, "failed");
        Ok(())
    }

    /// Advance one deterministic tick and return the current report.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("quest step must be positive and finite"));
        }
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("quest tick overflow"))?;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "quests": self.quests.len(),
            "active": self.quests.values()
                .filter(|quest| quest.state == QuestState::Active).count(),
            "completed": self.quests.values()
                .filter(|quest| quest.state == QuestState::Completed).count(),
            "events": self.events.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "quests": self.quests.values().map(Quest::to_json).collect::<Vec<_>>(),
            "progress": self.progress.iter().map(|(quest, counters)| json!({
                "quest": quest,
                "objectives": counters,
            })).collect::<Vec<_>>(),
            "events": self.events.iter().map(QuestEvent::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim after validating its schema and contents.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("quest snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported quest snapshot schema"));
        }
        let settings = QuestSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("quest snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);
        for entry in value.get("quests").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("quest snapshot needs quests"))? {
            runtime.add_quest(Quest::from_json(entry)?)?;
        }
        for entry in value.get("progress").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("quest snapshot needs progress"))? {
            let quest = entry.get("quest").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("quest progress needs a quest"))?;
            let objectives = entry.get("objectives").and_then(Value::as_object)
                .ok_or_else(|| KeystoneError::invalid("quest progress needs objectives"))?;
            let mut counters = BTreeMap::new();
            for (id, amount) in objectives {
                let amount = amount.as_u64()
                    .ok_or_else(|| KeystoneError::invalid("quest progress needs integer counts"))?;
                counters.insert(id.clone(), amount);
            }
            if runtime.progress.insert(quest.to_string(), counters).is_some() {
                return Err(KeystoneError::invalid("duplicate quest progress in snapshot"));
            }
        }
        runtime.events = value.get("events").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("quest snapshot needs events"))?
            .iter().map(QuestEvent::from_json).collect::<Result<Vec<_>>>()?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("quest snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(QuestSettings::new(0, 8).is_err());
        assert!(QuestSettings::new(8, 0).is_err());
        let settings = QuestSettings::new(8, 16).unwrap();
        assert_eq!(settings.report()["max_quests"], 8);
        assert_eq!(settings.report()["max_events"], 16);
        assert_eq!(QuestSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn start_requires_inactive() {
        let mut runtime = QuestRuntime::new(QuestSettings::new(4, 8).unwrap());
        assert!(runtime.start("missing").is_err());
        runtime.add_quest(Quest {
            id: "q".to_string(),
            name: "Quest".to_string(),
            objectives: vec![QuestObjective {
                id: "kills".to_string(),
                counter: "kills".to_string(),
                target: 1,
            }],
            state: QuestState::Inactive,
        }).unwrap();
        runtime.start("q").unwrap();
        assert_eq!(runtime.quests()["q"].state, QuestState::Active);
        assert!(runtime.start("q").is_err());
        runtime.progress("kills", 1).unwrap();
        assert_eq!(runtime.quests()["q"].state, QuestState::Completed);
        assert!(runtime.start("q").is_err());
    }
}
