//! Deterministic fuzzy command palette with replayable scoring state.
//!
//! Matching is pure CPU: a greedy subsequence walk over Unicode scalar values
//! with a bounded gap penalty. No editor surface or GPU work is involved.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A registered palette command.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandSpec {
    pub id: String,
    pub title: String,
    pub category: String,
}

impl CommandSpec {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "title": self.title, "category": self.category})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("command id is required"))?
            .to_string();
        let title = value.get("title").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("command title is required"))?
            .to_string();
        let category = value
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(Self { id, title, category })
    }
}

/// Validated bounds and matching mode for a palette.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteSettings {
    pub max_results: usize,
    pub min_score: i32,
    pub case_sensitive: bool,
}

impl PaletteSettings {
    pub fn new(max_results: usize, min_score: i32, case_sensitive: bool) -> Result<Self> {
        if !(1..=64).contains(&max_results) {
            return Err(KeystoneError::invalid("max_results must be between 1 and 64"));
        }
        Ok(Self { max_results, min_score, case_sensitive })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_results": self.max_results,
            "min_score": self.min_score,
            "case_sensitive": self.case_sensitive,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_results = value
            .get("max_results")
            .and_then(Value::as_u64)
            .and_then(|limit| usize::try_from(limit).ok())
            .unwrap_or(0);
        let min_score = value
            .get("min_score")
            .and_then(Value::as_i64)
            .and_then(|score| i32::try_from(score).ok())
            .unwrap_or(0);
        let case_sensitive = value
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Self::new(max_results, min_score, case_sensitive)
    }

    pub fn report(&self) -> Value {
        json!({
            "max_results": self.max_results,
            "min_score": self.min_score,
            "case_sensitive": self.case_sensitive,
        })
    }
}

/// One matched command in a ranked palette result set.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoredCommand {
    pub id: String,
    pub title: String,
    pub score: i32,
}

/// Fixed-step palette holding registered commands, the active query and history.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandPalette {
    settings: PaletteSettings,
    commands: BTreeMap<String, CommandSpec>,
    query: String,
    history: Vec<String>,
    tick: u64,
}

impl CommandPalette {
    pub fn new(settings: PaletteSettings) -> Self {
        Self {
            settings,
            commands: BTreeMap::new(),
            query: String::new(),
            history: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &PaletteSettings { &self.settings }

    pub fn history(&self) -> &[String] { &self.history }

    pub fn query(&self) -> &str { &self.query }

    pub fn register(&mut self, command: CommandSpec) -> Result<()> {
        if command.id.trim().is_empty() {
            return Err(KeystoneError::invalid("command id must be non-blank"));
        }
        if command.title.trim().is_empty() {
            return Err(KeystoneError::invalid("command title must be non-blank"));
        }
        if self.commands.contains_key(&command.id) {
            return Err(KeystoneError::invalid(format!(
                "duplicate command id: {}", command.id
            )));
        }
        self.commands.insert(command.id.clone(), command);
        Ok(())
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query.trim().to_string();
    }

    /// Greedy subsequence score: +10 per matched char, +10 at label index 0,
    /// +8 for consecutive matches, and -min(gap, 3) for each skipped run.
    pub fn score(query: &str, title: &str, case_sensitive: bool) -> Option<i32> {
        let needle: Vec<char> = if case_sensitive {
            query.chars().collect()
        } else {
            query.to_lowercase().chars().collect()
        };
        let label: Vec<char> = if case_sensitive {
            title.chars().collect()
        } else {
            title.to_lowercase().chars().collect()
        };

        let mut score = 0i32;
        let mut cursor = 0usize;
        let mut previous: Option<usize> = None;
        for wanted in needle {
            let offset = label[cursor..].iter().position(|ch| *ch == wanted)?;
            let index = cursor + offset;
            score += 10;
            if index == 0 {
                score += 10;
            }
            if let Some(prev) = previous {
                if index == prev + 1 {
                    score += 8;
                } else {
                    score -= (index - prev - 1).min(3) as i32;
                }
            }
            previous = Some(index);
            cursor = index + 1;
        }
        Some(score)
    }

    /// Rank all commands by descending score, then ascending id.
    pub fn results(&self) -> Vec<ScoredCommand> {
        let mut ranked: Vec<ScoredCommand> = self.commands.values()
            .filter_map(|command| {
                let score = Self::score(&self.query, &command.title, self.settings.case_sensitive)?;
                if score < self.settings.min_score {
                    return None;
                }
                Some(ScoredCommand {
                    id: command.id.clone(),
                    title: command.title.clone(),
                    score,
                })
            })
            .collect();
        ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
        ranked.truncate(self.settings.max_results);
        ranked
    }

    /// Execute a registered command, recording it as the most recent history entry.
    pub fn execute(&mut self, id: &str) -> Result<String> {
        if !self.commands.contains_key(id) {
            return Err(KeystoneError::invalid(format!("unknown command id: {id}")));
        }
        self.history.retain(|entry| entry != id);
        self.history.push(id.to_string());
        if self.history.len() > 32 {
            self.history.remove(0);
        }
        self.tick += 1;
        Ok(id.to_string())
    }

    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("palette step must be positive and finite"));
        }
        self.tick += 1;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "commands": self.commands.len(),
            "history": self.history,
            "query": self.query,
            "top": self.results().into_iter().map(|result| result.id).collect::<Vec<_>>(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "commands": self.commands.values().map(CommandSpec::to_json).collect::<Vec<_>>(),
            "query": self.query,
            "history": self.history,
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64).unwrap_or(0);
        if schema != 1 {
            return Err(KeystoneError::invalid("command palette schema must be 1"));
        }
        let settings = value
            .get("settings")
            .ok_or_else(|| KeystoneError::invalid("palette settings are required"))?;
        let settings = PaletteSettings::from_json(settings)?;
        let mut commands = BTreeMap::new();
        if let Some(items) = value.get("commands").and_then(Value::as_array) {
            for item in items {
                let command = CommandSpec::from_json(item)?;
                commands.insert(command.id.clone(), command);
            }
        }
        let query = value
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let history = value
            .get("history")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, commands, query, history, tick })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_limit() {
        assert!(PaletteSettings::new(0, 0, false).is_err());
        assert!(PaletteSettings::new(65, 0, false).is_err());
        let settings = PaletteSettings::new(8, 0, false).unwrap();
        let restored = PaletteSettings::from_json(&settings.to_json()).unwrap();
        assert_eq!(restored, settings);
        assert_eq!(settings.report()["max_results"], 8);
    }

    #[test]
    fn score_subsequence() {
        assert_eq!(CommandPalette::score("sv", "Save File", false), Some(29));
        assert_eq!(CommandPalette::score("sv", "View Viewport", false), None);
        assert_eq!(CommandPalette::score("sv", "sv", true), Some(38));
        assert_eq!(CommandPalette::score("SV", "Save File", true), None);
        assert_eq!(CommandPalette::score("", "Save File", false), Some(0));
    }
}
