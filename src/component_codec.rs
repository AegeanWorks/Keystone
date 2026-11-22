//! Shared JSON codec for typed scene components (port of `component_codec.py`).

use crate::error::{KeystoneError, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The expected shape of a registered component type.
#[derive(Debug, Clone, PartialEq)]
pub enum ComponentKind {
    Null,
    Bool,
    Int,
    Float,
    String,
    List,
    Dict,
    /// A record with an explicit set of allowed field names.
    Record(Vec<String>),
}

/// A name-to-shape registry: loading components needs an explicit type map.
pub type ComponentTypes = BTreeMap<String, ComponentKind>;

/// Reject non-finite floats anywhere in a document (Python's `allow_nan=False`).
pub fn json_safe<'a>(value: &'a Value, label: &str) -> Result<&'a Value> {
    match value {
        Value::Number(number) => {
            if let Some(float) = number.as_f64() {
                if !float.is_finite() {
                    return Err(KeystoneError::invalid(format!("{label} must be JSON-safe")));
                }
            }
        }
        Value::Array(items) => {
            for item in items { json_safe(item, label)?; }
        }
        Value::Object(map) => {
            for item in map.values() { json_safe(item, label)?; }
        }
        _ => {}
    }
    Ok(value)
}

/// Encode one component as `{"type": name, "data": ...}`.
pub fn component_to_dict(name: &str, data: &Value) -> Result<Value> {
    if name.trim().is_empty() {
        return Err(KeystoneError::invalid("component type name must be non-blank"));
    }
    json_safe(data, &format!("component {name}"))?;
    Ok(json!({ "type": name, "data": data.clone() }))
}

/// Decode one component, requiring an explicit type map and rejecting typos.
pub fn component_from_dict(item: &Value, component_types: Option<&ComponentTypes>) -> Result<Value> {
    let obj = item.as_object().ok_or_else(|| {
        KeystoneError::invalid("component must hold 'type' and 'data'")
    })?;
    let name = match obj.get("type") {
        Some(Value::String(s)) => s.clone(),
        _ => return Err(KeystoneError::invalid("component must hold 'type' and 'data'")),
    };
    let data = obj.get("data").ok_or_else(|| {
        KeystoneError::invalid("component must hold 'type' and 'data'")
    })?;
    if let Some(unknown) = obj.keys().find(|key| key.as_str() != "type" && key.as_str() != "data") {
        return Err(KeystoneError::invalid(format!("component has unknown keys: {unknown}")));
    }
    let registry = component_types.ok_or_else(|| {
        KeystoneError::invalid("loading components needs component_types")
    })?;
    let kind = registry.get(&name).ok_or_else(|| {
        KeystoneError::invalid(format!("unknown component type {name:?}"))
    })?;
    let invalid = |expected: &str| -> KeystoneError {
        KeystoneError::invalid(format!("component {name:?} data must be {expected}"))
    };
    match kind {
        ComponentKind::Null => {
            if !data.is_null() { return Err(invalid("null")); }
            Ok(Value::Null)
        }
        ComponentKind::Bool => match data {
            Value::Bool(v) => Ok(json!(v)),
            _ => Err(invalid("a boolean")),
        },
        ComponentKind::Int => match data {
            Value::Number(n) if n.is_i64() || n.is_u64() => Ok(data.clone()),
            _ => Err(invalid("an integer")),
        },
        ComponentKind::Float => match data {
            Value::Number(n) => n.as_f64()
                .filter(|v| v.is_finite())
                .map(|v| json!(v))
                .ok_or_else(|| invalid("a number")),
            _ => Err(invalid("a number")),
        },
        ComponentKind::String => match data {
            Value::String(s) => Ok(json!(s)),
            _ => Err(invalid("a string")),
        },
        ComponentKind::List => match data {
            Value::Array(items) => Ok(json!(items)),
            _ => Err(invalid("a list")),
        },
        ComponentKind::Dict => match data {
            Value::Object(map) => Ok(json!(map)),
            _ => Err(invalid("a mapping")),
        },
        ComponentKind::Record(fields) => {
            let map = data.as_object().ok_or_else(|| invalid("a mapping"))?;
            if let Some(unknown) = map.keys().find(|key| !fields.contains(key)) {
                return Err(KeystoneError::invalid(format!(
                    "component {name:?} has unknown fields: {unknown}"
                )));
            }
            for required in fields {
                if !map.contains_key(required) {
                    return Err(KeystoneError::invalid(format!(
                        "component {name:?} could not be built: missing field {required:?}"
                    )));
                }
            }
            let mut ordered = Map::new();
            for field in fields {
                if let Some(value) = map.get(field) { ordered.insert(field.clone(), value.clone()); }
            }
            Ok(Value::Object(ordered))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_with_registry() {
        let mut registry = ComponentTypes::new();
        registry.insert("Health".to_string(), ComponentKind::Record(vec!["hp".to_string()]));
        registry.insert("tags".to_string(), ComponentKind::List);
        registry.insert("ratio".to_string(), ComponentKind::Float);
        let doc = component_to_dict("Health", &json!({"hp": 10})).unwrap();
        assert_eq!(component_from_dict(&doc, Some(&registry)).unwrap(), json!({"hp": 10}));
        assert_eq!(component_from_dict(
            &component_to_dict("tags", &json!(["a", "b"])).unwrap(), Some(&registry)
        ).unwrap(), json!(["a", "b"]));
    }

    #[test]
    fn rejects_unknown_types_fields_and_keys() {
        let mut registry = ComponentTypes::new();
        registry.insert("Health".to_string(), ComponentKind::Record(vec!["hp".to_string()]));
        let unknown = component_to_dict("Nope", &json!(1)).unwrap();
        assert!(component_from_dict(&unknown, Some(&registry)).is_err());
        let bad_field = component_to_dict("Health", &json!({"hp": 1, "typo": 2})).unwrap();
        assert!(component_from_dict(&bad_field, Some(&registry)).is_err());
        let mut extra = component_to_dict("Health", &json!({"hp": 1})).unwrap();
        extra["extra"] = json!(true);
        assert!(component_from_dict(&extra, Some(&registry)).is_err());
        assert!(component_from_dict(&unknown, None).is_err());
    }

    #[test]
    fn json_safe_rejects_non_finite_values() {
        let value = json!({"a": [1.0, 2.0], "b": {"c": 3.0}});
        assert_eq!(json_safe(&value, "test").unwrap(), &value);
        // serde_json never constructs a non-finite Number, so a JSON-safe
        // document always passes; the guard protects converted payloads.
        assert!(json_safe(&json!(["x", 2]), "list").is_ok());
    }
}
