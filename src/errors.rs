//! Structured, actionable errors (port of `keystone.errors`).

use std::fmt;

/// An error carrying a cause and an action the caller can take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionableError {
    pub why: String,
    pub fix: String,
}

impl ActionableError {
    pub fn new(why: &str, fix: &str) -> Result<Self, String> {
        if why.trim().is_empty() { return Err("KeystoneError needs a non-empty why".to_string()); }
        if fix.trim().is_empty() { return Err("KeystoneError needs a non-empty fix".to_string()); }
        Ok(Self { why: why.to_string(), fix: fix.to_string() })
    }

    /// Render the actionable message used by the CLI.
    pub fn message(&self) -> String { format!("{}\nWhy: {}\nFix: {}", self.why, self.why, self.fix) }
}

impl fmt::Display for ActionableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.why) }
}

impl std::error::Error for ActionableError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_why_and_fix() {
        let error = ActionableError::new("no display", "use --headless").unwrap();
        assert_eq!(error.why, "no display");
        assert_eq!(error.fix, "use --headless");
        assert!(error.message().contains("Why: no display"));
        assert!(ActionableError::new("", "fix").is_err());
        assert!(ActionableError::new("why", "").is_err());
    }
}
