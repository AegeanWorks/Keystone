//! Uniform error type shared by every Keystone module.
//!
//! Mirrors the Python package's habit of raising `TypeError`/`ValueError` for
//! bad input: invalid input and invalid state are distinct from I/O and JSON
//! failures so callers can react precisely.

use std::fmt;

/// Broad category of a Keystone failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// An argument had the wrong type, shape, or value.
    InvalidArgument,
    /// An operation was attempted on an object in an invalid state.
    InvalidState,
    /// A filesystem operation failed.
    Io,
    /// A JSON document was malformed or did not match the schema.
    Json,
}

/// The error type returned by fallible Keystone operations.
#[derive(Debug, Clone)]
pub struct KeystoneError {
    pub kind: ErrorKind,
    pub message: String,
}

impl KeystoneError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidArgument, message)
    }

    pub fn state(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidState, message)
    }
}

impl fmt::Display for KeystoneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            ErrorKind::InvalidArgument => "invalid argument",
            ErrorKind::InvalidState => "invalid state",
            ErrorKind::Io => "io error",
            ErrorKind::Json => "json error",
        };
        f.write_str(label)
    }
}

impl std::error::Error for KeystoneError {}

impl From<std::io::Error> for KeystoneError {
    fn from(err: std::io::Error) -> Self {
        Self::new(ErrorKind::Io, err.to_string())
    }
}

impl From<serde_json::Error> for KeystoneError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(ErrorKind::Json, err.to_string())
    }
}

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, KeystoneError>;
