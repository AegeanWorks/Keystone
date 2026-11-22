//! Bounded undo/redo history for engine and game state (port of `keystone.history`).

use crate::error::{KeystoneError, Result};
use serde_json::Value;

/// A small, bounded undo/redo stack of JSON-safe snapshots.
///
/// Values are cloned on push and on read, so a caller can never mutate a stored
/// state by changing the document it passed in.
#[derive(Debug, Clone)]
pub struct History {
    capacity: usize,
    values: Vec<Value>,
    index: isize,
}

impl History {
    pub fn new(capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(KeystoneError::invalid("history capacity must be positive"));
        }
        Ok(Self { capacity, values: Vec::new(), index: -1 })
    }

    pub fn with_defaults() -> Self { Self::new(64).expect("default capacity is valid") }

    pub fn capacity(&self) -> usize { self.capacity }
    pub fn len(&self) -> usize { self.values.len() }
    pub fn is_empty(&self) -> bool { self.values.is_empty() }
    pub fn can_undo(&self) -> bool { self.index > 0 }
    pub fn can_redo(&self) -> bool {
        self.index >= 0 && (self.index as usize) < self.values.len().saturating_sub(1)
    }
    pub fn redo_available(&self) -> bool { self.can_redo() }

    /// Record a new snapshot and discard any redo branch.
    pub fn push(&mut self, value: &Value) {
        if self.index >= 0 && (self.index as usize) < self.values.len().saturating_sub(1) {
            self.values.truncate(self.index as usize + 1);
        }
        self.values.push(value.clone());
        self.index = self.values.len() as isize - 1;
        while self.values.len() > self.capacity {
            self.values.remove(0);
            self.index = if self.index > 0 { self.index - 1 }
                else if !self.values.is_empty() { 0 }
                else { -1 };
        }
    }

    /// Move to the previous snapshot and return it, or `None` at the bottom.
    pub fn undo(&mut self) -> Option<Value> {
        if !self.can_undo() { return None; }
        self.index -= 1;
        self.values.get(self.index as usize).cloned()
    }

    /// Move to the next snapshot and return it, or `None` at the top.
    pub fn redo(&mut self) -> Option<Value> {
        if !self.can_redo() { return None; }
        self.index += 1;
        self.values.get(self.index as usize).cloned()
    }

    /// The current snapshot without moving, or `None` when empty.
    pub fn peek(&self) -> Option<Value> {
        if self.index < 0 { return None; }
        self.values.get(self.index as usize).cloned()
    }

    /// All retained snapshots in chronological order.
    pub fn values(&self) -> Vec<Value> { self.values.clone() }

    pub fn clear(&mut self) {
        self.values.clear();
        self.index = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn undo_redo_and_branch_discard() {
        let mut history = History::with_defaults();
        assert!(history.peek().is_none());
        history.push(&json!(1));
        history.push(&json!(2));
        assert_eq!(history.peek(), Some(json!(2)));
        assert_eq!(history.undo(), Some(json!(1)));
        assert_eq!(history.redo(), Some(json!(2)));
        assert_eq!(history.undo(), Some(json!(1)));
        history.push(&json!(3));
        assert!(!history.can_redo());
        assert_eq!(history.values(), vec![json!(1), json!(3)]);
        history.clear();
        assert!(history.is_empty());
    }

    #[test]
    fn capacity_drops_oldest_snapshots() {
        let mut history = History::new(3).unwrap();
        for value in 1..=5 { history.push(&json!(value)); }
        assert_eq!(history.values(), vec![json!(3), json!(4), json!(5)]);
        assert_eq!(history.peek(), Some(json!(5)));
        assert_eq!(history.undo(), Some(json!(4)));
        assert_eq!(history.undo(), Some(json!(3)));
        assert_eq!(history.undo(), None);
    }

    #[test]
    fn snapshots_are_isolated_from_callers() {
        let mut history = History::with_defaults();
        let mut value = json!({"a": 1});
        history.push(&value);
        value["a"] = json!(2);
        assert_eq!(history.peek(), Some(json!({"a": 1})));
        assert!(History::new(0).is_err());
    }
}
