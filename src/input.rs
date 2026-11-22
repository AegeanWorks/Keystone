//! Generic input mapping: named actions, axes and pointer look.
//! Port of `keystone.input`.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The default action-to-key bindings, mirroring Python's `DEFAULT_BINDINGS`.
pub fn default_bindings() -> BTreeMap<String, String> {
    let pairs = [
        ("forward", "w"), ("back", "s"), ("left", "a"), ("right", "d"),
        ("up", "e"), ("down", "q"), ("look_left", "left"), ("look_right", "right"),
        ("look_up", "up"), ("look_down", "down"), ("sprint", "left_shift"),
        ("toggle_capture", "f1"), ("toggle_ui", "h"), ("pause", "p"),
        ("confirm", "enter"), ("quit", "escape"),
    ];
    pairs.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect()
}

fn finite(value: &Value, label: &str) -> Result<f64> {
    match value {
        Value::Number(n) => {
            let v = n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("{label} must be finite")))?;
            if !v.is_finite() {
                return Err(KeystoneError::invalid(format!("{label} must be finite")));
            }
            Ok(v)
        }
        _ => Err(KeystoneError::invalid(format!("{label} must be a real number"))),
    }
}

fn binding_pair(action: &str, key: &str) -> Result<()> {
    if action.trim().is_empty() {
        return Err(KeystoneError::invalid("action name must be a non-blank string"));
    }
    if key.trim().is_empty() {
        return Err(KeystoneError::invalid("key name must be a non-blank string"));
    }
    Ok(())
}

fn read_string_map(value: Option<&Value>, label: &str) -> Result<BTreeMap<String, String>> {
    match value {
        None => Ok(BTreeMap::new()),
        Some(Value::Object(map)) => {
            let mut out = BTreeMap::new();
            for (action, key) in map {
                let key = key.as_str().ok_or_else(|| {
                    KeystoneError::invalid(format!("{label} key names must be strings"))
                })?;
                binding_pair(action, key)?;
                out.insert(action.clone(), key.to_string());
            }
            Ok(out)
        }
        Some(_) => Err(KeystoneError::invalid(format!("{label} must hold a mapping"))),
    }
}

/// One sampled input frame; games translate names into their own rules.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionState {
    pub forward: f64,
    pub right: f64,
    pub up: f64,
    pub look_yaw: f64,
    pub look_pitch: f64,
    pub pressed: BTreeSet<String>,
    pub held: BTreeSet<String>,
    pub pointer: (f64, f64),
    pub mouse_clicked: bool,
}

impl Default for ActionState {
    fn default() -> Self {
        Self {
            forward: 0.0, right: 0.0, up: 0.0, look_yaw: 0.0, look_pitch: 0.0,
            pressed: BTreeSet::new(), held: BTreeSet::new(),
            pointer: (0.0, 0.0), mouse_clicked: false,
        }
    }
}

impl ActionState {
    pub fn new(
        forward: f64, right: f64, up: f64, look_yaw: f64, look_pitch: f64,
        pressed: BTreeSet<String>, held: BTreeSet<String>,
        pointer: (f64, f64), mouse_clicked: bool,
    ) -> Result<Self> {
        let axes = [forward, right, up, look_yaw, look_pitch, pointer.0, pointer.1];
        if !axes.iter().all(|v| v.is_finite()) {
            return Err(KeystoneError::invalid("action axes and pointer must be finite"));
        }
        Ok(Self { forward, right, up, look_yaw, look_pitch, pressed, held, pointer, mouse_clicked })
    }

    /// A copy with edge-triggered presses cleared (used between simulation steps).
    pub fn without_pressed(&self) -> Self {
        let mut next = self.clone();
        next.pressed.clear();
        next.mouse_clicked = false;
        next
    }

    pub fn to_json(&self) -> Value {
        json!({
            "forward": self.forward,
            "right": self.right,
            "up": self.up,
            "look_yaw": self.look_yaw,
            "look_pitch": self.look_pitch,
            "pressed": self.pressed.iter().collect::<Vec<_>>(),
            "held": self.held.iter().collect::<Vec<_>>(),
            "pointer": [self.pointer.0, self.pointer.1],
            "mouse_clicked": self.mouse_clicked,
        })
    }

    pub fn from_json(data: &Value) -> Result<Self> {
        let obj = data.as_object().ok_or_else(|| KeystoneError::invalid("action must be a mapping"))?;
        let allowed = ["forward", "right", "up", "look_yaw", "look_pitch", "pressed", "held", "pointer", "mouse_clicked"];
        if let Some(name) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(KeystoneError::invalid(format!("action has unknown keys: {name}")));
        }
        let names = |key: &str| -> Result<BTreeSet<String>> {
            match obj.get(key) {
                None => Ok(BTreeSet::new()),
                Some(Value::Array(items)) => items.iter().map(|v| {
                    v.as_str().map(str::to_string).ok_or_else(|| {
                        KeystoneError::invalid(format!("{key} must be a list of action names"))
                    })
                }).collect(),
                _ => Err(KeystoneError::invalid(format!("{key} must be a list of action names"))),
            }
        };
        let pointer = match obj.get("pointer") {
            None => (0.0, 0.0),
            Some(Value::Array(items)) if items.len() == 2 => {
                (finite(&items[0], "pointer x")?, finite(&items[1], "pointer y")?)
            }
            _ => return Err(KeystoneError::invalid("pointer must be a pair of numbers")),
        };
        let axis = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(v) => finite(v, key),
            }
        };
        let clicked = match obj.get("mouse_clicked") {
            None => false,
            Some(Value::Bool(v)) => *v,
            _ => return Err(KeystoneError::invalid("mouse_clicked must be a boolean")),
        };
        Self::new(
            axis("forward", 0.0)?, axis("right", 0.0)?, axis("up", 0.0)?,
            axis("look_yaw", 0.0)?, axis("look_pitch", 0.0)?,
            names("pressed")?, names("held")?, pointer, clicked,
        )
    }
}

/// Minimal abstraction over a platform window, replacing Python's `GLContext`.
/// Keeps input sampling testable without a GPU or a window.
pub trait InputSource {
    fn key_down(&self, key: &str) -> bool;
    fn mouse_down(&self, button: &str) -> bool;
    fn cursor_position(&self) -> (f64, f64);
}

/// Maps keys and pointer motion to action names and continuous axes.
#[derive(Debug, Clone)]
pub struct InputMap {
    pub bindings: BTreeMap<String, String>,
    pub contexts: BTreeMap<String, BTreeMap<String, String>>,
    pub context: String,
    pub look_speed: f64,
    pub mouse_sensitivity: f64,
    pub mouse_enabled: bool,
    pub look_enabled: bool,
    held: BTreeSet<String>,
    last_pointer: Option<(f64, f64)>,
    mouse_held: bool,
}

impl Default for InputMap {
    fn default() -> Self {
        Self::new(None, 1.6, 0.0025, None, "gameplay").expect("default bindings are valid")
    }
}

impl InputMap {
    pub fn new(
        bindings: Option<BTreeMap<String, String>>,
        look_speed: f64,
        mouse_sensitivity: f64,
        contexts: Option<BTreeMap<String, BTreeMap<String, String>>>,
        context: &str,
    ) -> Result<Self> {
        if !look_speed.is_finite() || !mouse_sensitivity.is_finite() {
            return Err(KeystoneError::invalid("look_speed and mouse_sensitivity must be finite"));
        }
        if context.trim().is_empty() {
            return Err(KeystoneError::invalid("context must be a non-blank string"));
        }
        let mut base = default_bindings();
        if let Some(extra) = bindings {
            for (action, key) in extra {
                binding_pair(&action, &key)?;
                base.insert(action, key);
            }
        }
        let mut all = BTreeMap::new();
        all.insert("gameplay".to_string(), base.clone());
        if let Some(contexts) = contexts {
            for (name, mapping) in contexts {
                if name.trim().is_empty() {
                    return Err(KeystoneError::invalid("context names must be non-blank strings"));
                }
                let mut merged = base.clone();
                for (action, key) in mapping {
                    binding_pair(&action, &key)?;
                    merged.insert(action, key);
                }
                all.insert(name, merged);
            }
        }
        let active = all.get(context).cloned().unwrap_or_else(|| {
            all.insert(context.to_string(), base.clone());
            base
        });
        Ok(Self {
            bindings: active, contexts: all, context: context.to_string(),
            look_speed, mouse_sensitivity, mouse_enabled: true, look_enabled: true,
            held: BTreeSet::new(), last_pointer: None, mouse_held: false,
        })
    }

    pub fn bind(&mut self, action: &str, key: &str, context: Option<&str>) -> Result<()> {
        binding_pair(action, key)?;
        let target = context.unwrap_or(&self.context);
        if target.trim().is_empty() {
            return Err(KeystoneError::invalid("context must be a non-blank string"));
        }
        self.contexts.entry(target.to_string()).or_insert_with(|| self.bindings.clone())
            .insert(action.to_string(), key.to_string());
        if target == self.context {
            self.bindings.insert(action.to_string(), key.to_string());
        }
        Ok(())
    }

    pub fn set_context(&mut self, context: &str) -> Result<()> {
        if context.trim().is_empty() {
            return Err(KeystoneError::invalid("context must be a non-blank string"));
        }
        if !self.contexts.contains_key(context) {
            self.contexts.insert(context.to_string(), self.bindings.clone());
        }
        self.context = context.to_string();
        self.bindings = self.contexts[context].clone();
        self.held.clear();
        Ok(())
    }

    pub fn get_context_name(&self) -> &str {
        &self.context
    }

    pub fn list_contexts(&self) -> Vec<String> {
        self.contexts.keys().cloned().collect()
    }

    pub fn unbind(&mut self, action: &str) -> bool {
        let removed = self.bindings.remove(action).is_some();
        if let Some(map) = self.contexts.get_mut(&self.context) {
            map.remove(action);
        }
        removed
    }

    pub fn list_actions(&self) -> BTreeMap<String, String> {
        self.bindings.clone()
    }

    /// Declared buttons that no binding in any context can produce.
    pub fn unbound_buttons(&self, buttons: &[String]) -> Vec<String> {
        let mut bound = BTreeSet::new();
        for map in self.contexts.values() {
            bound.extend(map.keys().cloned());
        }
        bound.extend(self.bindings.keys().cloned());
        let mut out: Vec<String> = buttons.iter()
            .filter(|name| !name.trim().is_empty() && !bound.contains(*name))
            .cloned()
            .collect();
        out.sort();
        out
    }

    /// Bound key names the supplied context cannot sample.
    pub fn unknown_keys(&self, supported: &[String]) -> Vec<String> {
        let allowed: BTreeSet<&str> = supported.iter().map(String::as_str).collect();
        let mut out: Vec<String> = self.bindings.values()
            .filter(|key| !allowed.contains(key.as_str()))
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub fn to_json(&self) -> Value {
        let contexts: Map<String, Value> = self.contexts.iter()
            .map(|(name, map)| {
                (name.clone(), Value::Object(map.iter().map(|(a, k)| {
                    (a.clone(), Value::String(k.clone()))
                }).collect()))
            })
            .collect();
        json!({
            "schema": 2,
            "bindings": self.bindings,
            "contexts": contexts,
            "context": self.context,
            "look_speed": self.look_speed,
            "mouse_sensitivity": self.mouse_sensitivity,
        })
    }

    pub fn from_json(data: &Value) -> Result<Self> {
        let obj = data.as_object().ok_or_else(|| {
            KeystoneError::invalid("input bindings document must be a mapping")
        })?;
        let schema = match obj.get("schema") {
            None => 1,
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
            _ => return Err(KeystoneError::invalid("unsupported input bindings schema")),
        };
        if !(1..=2).contains(&schema) {
            return Err(KeystoneError::invalid("unsupported input bindings schema"));
        }
        let get_f64 = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(v) => finite(v, key),
            }
        };
        let mut bindings = default_bindings();
        bindings.extend(read_string_map(obj.get("bindings"), "input bindings")?);
        let context = match obj.get("context") {
            None => "gameplay".to_string(),
            Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
            _ => return Err(KeystoneError::invalid("context must be a non-blank string")),
        };
        let mut all = BTreeMap::new();
        all.insert("gameplay".to_string(), bindings.clone());
        if schema == 2 {
            match obj.get("contexts") {
                None => {}
                Some(Value::Object(contexts)) => {
                    for (name, mapping) in contexts {
                        if name.trim().is_empty() {
                            return Err(KeystoneError::invalid("context names must be non-blank strings"));
                        }
                        let mut saved = default_bindings();
                        saved.extend(read_string_map(Some(mapping), "context bindings")?);
                        all.insert(name.clone(), saved);
                    }
                }
                Some(_) => return Err(KeystoneError::invalid("input contexts must hold a mapping")),
            }
            all.entry("gameplay".to_string()).or_insert_with(|| bindings.clone());
            all.entry(context.clone()).or_insert_with(|| bindings.clone());
        }
        let active = all.get(&context).cloned().unwrap_or_else(|| bindings.clone());
        Ok(Self {
            bindings: active, contexts: all, context,
            look_speed: get_f64("look_speed", 1.6)?,
            mouse_sensitivity: get_f64("mouse_sensitivity", 0.0025)?,
            mouse_enabled: true, look_enabled: true,
            held: BTreeSet::new(), last_pointer: None, mouse_held: false,
        })
    }

    pub fn set_mouse_enabled(&mut self, enabled: bool) {
        if self.mouse_enabled == enabled { return; }
        self.mouse_enabled = enabled;
        self.look_enabled = enabled;
        self.last_pointer = None;
    }

    pub fn set_look_enabled(&mut self, enabled: bool) {
        if self.look_enabled == enabled { return; }
        self.look_enabled = enabled;
        self.last_pointer = None;
    }

    /// Sample one input frame from a platform source.
    pub fn sample<S: InputSource>(&mut self, source: &S, dt: f64) -> Result<ActionState> {
        let mut held = BTreeSet::new();
        for (action, key) in &self.bindings {
            if source.key_down(key) {
                held.insert(action.clone());
            }
        }
        let pressed: BTreeSet<String> = held.difference(&self.held).cloned().collect();
        self.held = held.clone();
        let mouse = source.mouse_down("left");
        let clicked = mouse && self.mouse_enabled && !self.mouse_held;
        self.mouse_held = mouse;
        let (x, y) = source.cursor_position();
        let (dx, dy) = match (self.look_enabled, self.last_pointer) {
            (true, Some((lx, ly))) => (x - lx, y - ly),
            _ => (0.0, 0.0),
        };
        self.last_pointer = Some((x, y));
        let flag = |action: &str| if held.contains(action) { 1.0 } else { 0.0 };
        let mut yaw = (flag("look_right") - flag("look_left")) * self.look_speed * dt;
        let mut pitch = (flag("look_up") - flag("look_down")) * self.look_speed * dt;
        if self.look_enabled {
            yaw += dx * self.mouse_sensitivity;
            pitch -= dy * self.mouse_sensitivity;
        }
        ActionState::new(
            flag("forward") - flag("back"), flag("right") - flag("left"),
            flag("up") - flag("down"), yaw, pitch,
            pressed, held, (x, y), clicked,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSource {
        keys: BTreeSet<String>,
        mouse: bool,
        cursor: (f64, f64),
    }
    impl InputSource for FakeSource {
        fn key_down(&self, key: &str) -> bool { self.keys.contains(key) }
        fn mouse_down(&self, button: &str) -> bool { button == "left" && self.mouse }
        fn cursor_position(&self) -> (f64, f64) { self.cursor }
    }

    #[test]
    fn default_bindings_and_contexts() {
        let m = InputMap::default();
        assert_eq!(m.bindings["forward"], "w");
        assert_eq!(m.list_contexts(), vec!["gameplay"]);
        let mut m = m;
        m.bind("slot1", "1", None).unwrap();
        assert_eq!(m.bindings["slot1"], "1");
        m.set_context("menu").unwrap();
        assert_eq!(m.get_context_name(), "menu");
        assert_eq!(m.bindings["slot1"], "1");
        m.unbind("slot1");
        assert!(!m.bindings.contains_key("slot1"));
    }

    #[test]
    fn action_state_json_round_trip() {
        let mut pressed = BTreeSet::new();
        pressed.insert("jump".to_string());
        let a = ActionState::new(1.0, -1.0, 0.0, 0.5, 0.0, pressed, BTreeSet::new(), (3.0, 4.0), true).unwrap();
        let doc = a.to_json();
        let restored = ActionState::from_json(&doc).unwrap();
        assert_eq!(restored, a);
        assert!(!restored.without_pressed().mouse_clicked);
        assert!(ActionState::from_json(&json!({"oops": 1})).is_err());
    }

    #[test]
    fn sampling_derives_axes_and_edges() {
        let mut map = InputMap::default();
        let source = FakeSource {
            keys: ["w", "right_shift"].iter().map(|s| s.to_string()).collect(),
            mouse: true,
            cursor: (0.0, 0.0),
        };
        let a = map.sample(&source, 0.1).unwrap();
        assert_eq!(a.forward, 1.0);
        assert!(a.pressed.contains("forward"));
        assert!(a.mouse_clicked);
        let again = map.sample(&source, 0.1).unwrap();
        assert!(again.pressed.is_empty());
        assert!(!again.mouse_clicked);
    }

    #[test]
    fn binding_diagnostics() {
        let m = InputMap::default();
        let buttons: Vec<String> = ["forward", "slot1"].iter().map(|s| s.to_string()).collect();
        assert_eq!(m.unbound_buttons(&buttons), vec!["slot1"]);
        let supported: Vec<String> = ["w", "s", "a", "d", "q", "e"].iter().map(|s| s.to_string()).collect();
        let unknown = m.unknown_keys(&supported);
        assert!(unknown.contains(&"left".to_string()));
        assert!(unknown.contains(&"escape".to_string()));
    }
}
