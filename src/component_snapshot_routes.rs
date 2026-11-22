// 1:1 counterpart of Python keystone/web/component_snapshot_routes.py
use crate::error::Result;
use crate::web_routes::dispatch;
use serde_json::Value;

pub const ENDPOINT: &str = "/api/component-snapshot";

/// Handle one request payload for this route family.
pub fn handle(payload: Option<&Value>) -> Result<Value> {
    dispatch(ENDPOINT, "POST", payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_delegates_to_endpoint() {
        assert!(ENDPOINT.starts_with("/api/"));
        assert!(handle(None).is_ok());
        assert!(handle(Some(&serde_json::json!({}))).is_ok());
    }
}
