//! Engine version constants (port of `keystone/_version.py`).

pub const VERSION: &str = "0.46.0";

/// Machine-readable version document.
pub fn describe() -> serde_json::Value {
    serde_json::json!({"schema": 1, "version": VERSION})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_version() {
        assert_eq!(VERSION, crate::VERSION);
        assert_eq!(describe()["version"], VERSION);
    }
}
