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

impl ActionableError {
    /// Wrap a lower-level Keystone error with a generic but actionable fix.
    pub fn from_keystone(error: crate::error::KeystoneError) -> Self {
        let fix = match error.kind {
            crate::error::ErrorKind::InvalidArgument => "Check the command arguments and retry.",
            crate::error::ErrorKind::InvalidState => "Restore a valid state before retrying.",
            crate::error::ErrorKind::Io => "Verify that paths exist and are writable.",
            crate::error::ErrorKind::Json => "Validate the JSON document and retry.",
        };
        Self { why: error.message, fix: fix.to_string() }
    }

    /// Wrap a data-load failure so the advice names the offending file rather
    /// than guessing a factory problem (M3 / capability 1 acceptance criterion).
    pub fn from_data_load(error: crate::error::KeystoneError, path: &std::path::Path) -> Self {
        let displayed = path.display().to_string();
        // A loader may already carry a precise Why:/Fix: pair; split it so the
        // CLI renders the markers once instead of nesting them.
        if let (Some(why_at), Some(fix_at)) = (error.message.rfind("Why:"), error.message.rfind("Fix:")) {
            if why_at < fix_at {
                let why = error.message[..why_at].trim().trim_end_matches('.').to_string();
                let fix = error.message[fix_at + 4..].trim().to_string();
                if !why.is_empty() && !fix.is_empty() {
                    return Self { why, fix };
                }
            }
        }
        let fix = match error.kind {
            crate::error::ErrorKind::Json => format!(
                "Repair the JSON in {displayed} (or restore it from a backup) and retry."),
            crate::error::ErrorKind::Io => format!(
                "Check that {displayed} exists and is readable, then retry."),
            _ => format!("Inspect {displayed} for the invalid field, correct it, and retry."),
        };
        Self { why: format!("{} (in {displayed})", error.message), fix }
    }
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
