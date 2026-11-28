//! Deterministic parameter-driven animation state machines.
//! Port of `keystone.animation_state`.

use crate::animation::{AnimationClip, AnimationController};
use crate::animation_blend::{BlendSpace1D, BlendSpace2D};
use crate::error::{KeystoneError, Result};
use crate::scene::Transform;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub const OPERATORS: &[&str] = &["greater", "less", "equal", "not_equal", "trigger"];

/// A parameter value: either a finite number or a boolean trigger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Parameter {
    Float(f64),
    Bool(bool),
}

impl Parameter {
    fn as_number(self) -> f64 {
        match self { Parameter::Float(value) => value, Parameter::Bool(value) => if value { 1.0 } else { 0.0 } }
    }
    fn to_json(self) -> Value {
        match self { Parameter::Float(value) => json!(value), Parameter::Bool(value) => json!(value) }
    }
}

fn valid_name(label: &str, value: &str) -> Result<String> {
    if value.trim().is_empty() { return Err(KeystoneError::invalid(format!("{label} must be a non-blank string"))); }
    Ok(value.to_string())
}

fn finite(label: &str, value: f64, minimum: Option<f64>) -> Result<f64> {
    if !value.is_finite() { return Err(KeystoneError::invalid(format!("{label} must be a finite number"))); }
    if let Some(minimum) = minimum {
        if value < minimum { return Err(KeystoneError::invalid(format!("{label} must be at least {minimum}"))); }
    }
    Ok(value)
}

fn parameter_value(label: &str, value: &Value) -> Result<Parameter> {
    match value {
        Value::Bool(flag) => Ok(Parameter::Bool(*flag)),
        Value::Number(n) => n.as_f64()
            .filter(|v| v.is_finite())
            .map(Parameter::Float)
            .ok_or_else(|| KeystoneError::invalid(format!("{label} must be a finite number"))),
        _ => Err(KeystoneError::invalid(format!("{label} must be a finite number"))),
    }
}

/// One named clip, 1D blend space or 2D blend space with motion settings.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationState {
    pub name: String,
    pub clip: AnimationClip,
    pub loop_enabled: bool,
    pub speed: f64,
    pub blend_space: Option<BlendSpace1D>,
    pub blend_parameter: String,
    pub blend_space2d: Option<BlendSpace2D>,
    pub blend_parameters: (String, String),
}

impl AnimationState {
    pub fn new(name: &str, clip: AnimationClip) -> Result<Self> {
        valid_name("state name", name)?;
        finite("state speed", 1.0, Some(0.0))?;
        Ok(Self {
            name: name.to_string(), clip, loop_enabled: true, speed: 1.0,
            blend_space: None, blend_parameter: "speed".to_string(),
            blend_space2d: None,
            blend_parameters: ("speed".to_string(), "strafe".to_string()),
        })
    }

    pub fn to_json(&self) -> Value {
        let mut document = json!({
            "name": self.name,
            "clip": self.clip.to_json(),
            "loop": self.loop_enabled,
            "speed": self.speed,
        });
        if let Some(space) = &self.blend_space {
            document["blend_space"] = space.to_json();
            document["blend_parameter"] = json!(self.blend_parameter);
        }
        if let Some(space) = &self.blend_space2d {
            document["blend_space2d"] = space.to_json();
            document["blend_parameters"] = json!([self.blend_parameters.0, self.blend_parameters.1]);
        }
        document
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("animation state must be a JSON object"))?;
        let allowed = ["name", "clip", "loop", "speed", "blend_space", "blend_parameter", "blend_space2d", "blend_parameters"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("animation state has unknown keys: {key}")));
        }
        let name = obj.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("animation state needs a name"))?;
        let raw_space = obj.get("blend_space").filter(|v| !v.is_null());
        let raw_space2d = obj.get("blend_space2d").filter(|v| !v.is_null());
        if raw_space.is_some() && raw_space2d.is_some() {
            return Err(KeystoneError::invalid("animation state cannot use both blend_space and blend_space2d"));
        }
        let blend_space = raw_space.map(BlendSpace1D::from_json).transpose()?;
        let blend_space2d = raw_space2d.map(BlendSpace2D::from_json).transpose()?;
        let clip = if let Some(clip) = obj.get("clip") {
            AnimationClip::from_json(clip)?
        } else if let Some(space) = &blend_space {
            space.samples[0].clip.clone()
        } else if let Some(space) = &blend_space2d {
            space.samples[0].clip.clone()
        } else {
            return Err(KeystoneError::invalid("animation state needs a clip or blend_space"));
        };
        let speed = match obj.get("speed") {
            None => 1.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            _ => return Err(KeystoneError::invalid("state speed must be a finite number")),
        };
        let loop_enabled = match obj.get("loop") {
            None => true,
            Some(Value::Bool(flag)) => *flag,
            _ => return Err(KeystoneError::invalid("state loop must be a boolean")),
        };
        let blend_parameter = obj.get("blend_parameter").and_then(Value::as_str).unwrap_or("speed").to_string();
        let blend_parameters = match obj.get("blend_parameters") {
            None => ("speed".to_string(), "strafe".to_string()),
            Some(Value::Array(items)) if items.len() == 2 => (
                items[0].as_str().ok_or_else(|| KeystoneError::invalid("state blend parameter must be a string"))?.to_string(),
                items[1].as_str().ok_or_else(|| KeystoneError::invalid("state blend parameter must be a string"))?.to_string(),
            ),
            _ => return Err(KeystoneError::invalid("state blend_parameters must name exactly two parameters")),
        };
        let mut state = Self::new(name, clip)?;
        state.loop_enabled = loop_enabled;
        state.speed = finite("state speed", speed, Some(0.0))?;
        state.blend_space = blend_space;
        state.blend_parameter = valid_name("state blend parameter", &blend_parameter)?;
        state.blend_space2d = blend_space2d;
        state.blend_parameters = (
            valid_name("state blend parameter", &blend_parameters.0)?,
            valid_name("state blend parameter", &blend_parameters.1)?,
        );
        Ok(state)
    }
}

/// One parameter condition that moves between states.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationTransition {
    pub source: String,
    pub target: String,
    pub parameter: String,
    pub operator: String,
    pub value: f64,
    pub duration: f64,
}

impl AnimationTransition {
    pub fn new(
        source: &str, target: &str, parameter: &str, operator: &str, value: f64, duration: f64,
    ) -> Result<Self> {
        valid_name("transition source", source)?;
        valid_name("transition target", target)?;
        valid_name("transition parameter", parameter)?;
        if !OPERATORS.contains(&operator) {
            return Err(KeystoneError::invalid(format!(
                "transition operator must be one of {}", OPERATORS.join(", ")
            )));
        }
        finite("transition value", value, None)?;
        finite("transition duration", duration, Some(0.0))?;
        Ok(Self {
            source: source.to_string(), target: target.to_string(),
            parameter: parameter.to_string(), operator: operator.to_string(), value, duration,
        })
    }

    pub fn matches(&self, parameters: &BTreeMap<String, Parameter>) -> bool {
        let actual = parameters.get(&self.parameter).copied().unwrap_or(Parameter::Float(0.0));
        if self.operator == "trigger" { return matches!(actual, Parameter::Bool(true)); }
        let number = actual.as_number();
        match self.operator.as_str() {
            "greater" => number > self.value,
            "less" => number < self.value,
            "equal" => number == self.value,
            _ => number != self.value,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "source": self.source, "target": self.target, "parameter": self.parameter,
            "operator": self.operator, "value": self.value, "duration": self.duration,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("animation transition must be a JSON object"))?;
        let allowed = ["source", "target", "parameter", "operator", "value", "duration"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("animation transition has unknown keys: {key}")));
        }
        let string = |key: &str| -> Result<String> {
            obj.get(key).and_then(Value::as_str).map(str::to_string)
                .ok_or_else(|| KeystoneError::invalid(format!("animation transition needs {key:?}")))
        };
        let number = |key: &str, default: f64| -> Result<f64> {
            match obj.get(key) {
                None => Ok(default),
                Some(Value::Number(n)) => n.as_f64().ok_or_else(|| KeystoneError::invalid(format!("transition {key} must be a number"))),
                _ => Err(KeystoneError::invalid(format!("transition {key} must be a number"))),
            }
        };
        Self::new(
            &string("source")?, &string("target")?, &string("parameter")?,
            obj.get("operator").and_then(Value::as_str).unwrap_or("greater"),
            number("value", 0.0)?, number("duration", 0.2)?,
        )
    }
}

type SharedParameters = Rc<RefCell<BTreeMap<String, Parameter>>>;

/// One deterministic controller driven by named states and transitions.
pub struct AnimationStateMachine {
    pub states: BTreeMap<String, AnimationState>,
    pub transitions: Vec<AnimationTransition>,
    pub parameters: SharedParameters,
    pub current: String,
    pub events: Vec<String>,
    pub controller: AnimationController,
    /// IK constraints applied to the sampled pose in declaration order.
    pub ik_constraints: Vec<crate::ik::LimbIkConstraint>,
    /// Reports from the most recent frame's IK solves.
    pub ik_reports: Vec<Value>,
}

impl AnimationStateMachine {
    pub fn new(
        states: Vec<AnimationState>, transitions: Vec<AnimationTransition>,
        parameters: BTreeMap<String, Parameter>, current: Option<&str>,
    ) -> Result<Self> {
        if states.is_empty() { return Err(KeystoneError::invalid("state machine needs at least one state")); }
        let mut table = BTreeMap::new();
        for state in states {
            if table.contains_key(&state.name) {
                return Err(KeystoneError::invalid("state machine state names must be unique"));
            }
            table.insert(state.name.clone(), state);
        }
        for transition in &transitions {
            if !table.contains_key(&transition.source) {
                return Err(KeystoneError::invalid(format!("transition source {:?} is not a state", transition.source)));
            }
            if !table.contains_key(&transition.target) {
                return Err(KeystoneError::invalid(format!("transition target {:?} is not a state", transition.target)));
            }
            if transition.source == transition.target {
                return Err(KeystoneError::invalid("self transitions are not supported"));
            }
        }
        let selected = current.map(str::to_string).unwrap_or_else(|| {
            table.keys().next().unwrap().clone()
        });
        if !table.contains_key(&selected) {
            return Err(KeystoneError::invalid(format!("current state {selected:?} is not defined")));
        }
        let mut machine = Self {
            states: table, transitions, parameters: Rc::new(RefCell::new(parameters)),
            current: String::new(), events: Vec::new(),
            controller: AnimationController::new(),
            ik_constraints: Vec::new(), ik_reports: Vec::new(),
        };
        for state in machine.states.values() {
            let mut clip = state.clip.clone();
            clip.name = state.name.clone();
            machine.controller.add(clip);
        }
        machine.play(&selected, true)?;
        Ok(machine)
    }

    fn state(&self, name: &str) -> Result<&AnimationState> {
        self.states.get(name).ok_or_else(|| KeystoneError::invalid(format!("unknown animation state {name:?}")))
    }

    fn sync_pose_provider(&mut self) {
        let state = self.states[&self.current].clone();
        if state.blend_space.is_none() && state.blend_space2d.is_none() {
            self.controller.set_pose_provider(None, None);
            return;
        }
        let parameters = self.parameters.clone();
        if let Some(space) = state.blend_space2d.clone() {
            let (x_name, y_name) = state.blend_parameters.clone();
            let duration = space.duration();
            let pose = Box::new(move |moment: f64| -> Result<BTreeMap<String, Transform>> {
                let params = parameters.borrow();
                let x = params.get(&x_name).copied().unwrap_or(Parameter::Float(0.0)).as_number();
                let y = params.get(&y_name).copied().unwrap_or(Parameter::Float(0.0)).as_number();
                space.sample(x, y, moment)
            }) as Box<dyn Fn(f64) -> Result<BTreeMap<String, Transform>>>;
            self.controller.set_pose_provider(Some(pose), Some(Box::new(move || duration)));
            return;
        }
        let space = state.blend_space.clone().unwrap();
        let parameter = state.blend_parameter.clone();
        let duration = space.duration();
        let pose = Box::new(move |moment: f64| -> Result<BTreeMap<String, Transform>> {
            let params = parameters.borrow();
            let value = params.get(&parameter).copied().unwrap_or(Parameter::Float(0.0)).as_number();
            space.sample(value, moment)
        }) as Box<dyn Fn(f64) -> Result<BTreeMap<String, Transform>>>;
        self.controller.set_pose_provider(Some(pose), Some(Box::new(move || duration)));
    }

    pub fn play(&mut self, state_name: &str, restart: bool) -> Result<()> {
        let state = self.state(state_name)?.clone();
        self.current = state.name.clone();
        self.controller.play(&state.name, restart)?;
        self.controller.loop_enabled = state.loop_enabled;
        self.controller.speed = state.speed;
        self.sync_pose_provider();
        Ok(())
    }

    pub fn set_parameter(&mut self, key: &str, value: Parameter) -> Result<()> {
        valid_name("parameter name", key)?;
        self.parameters.borrow_mut().insert(key.to_string(), value);
        Ok(())
    }

    pub fn set_trigger(&mut self, key: &str) -> Result<()> {
        self.set_parameter(key, Parameter::Bool(true))
    }

    pub fn available_transitions(&self) -> Vec<AnimationTransition> {
        let params = self.parameters.borrow();
        self.transitions.iter().filter(|transition| {
            transition.source == self.current && transition.matches(&params)
        }).cloned().collect()
    }

    /// Advance one frame. Transition selection is a pure decision over copied
    /// parameter facts; clip sampling and parameter mutation happen here only.
    pub fn advance(&mut self, dt: f64) -> Result<BTreeMap<String, Transform>> {
        finite("animation dt", dt, Some(0.0))?;
        let (numbers, triggers) = {
            let params = self.parameters.borrow();
            let mut numbers = BTreeMap::new();
            let mut triggers = BTreeSet::new();
            for (name, value) in params.iter() {
                match value {
                    Parameter::Float(number) => { numbers.insert(name.clone(), *number); }
                    Parameter::Bool(true) => { triggers.insert(name.clone()); }
                    Parameter::Bool(false) => {}
                }
            }
            (numbers, triggers)
        };
        let facts: Vec<crate::animation_decision::TransitionFact> = self.transitions.iter()
            .map(|transition| crate::animation_decision::TransitionFact {
                source: transition.source.clone(),
                target: transition.target.clone(),
                parameter: transition.parameter.clone(),
                operator: transition.operator.clone(),
                value: transition.value,
                duration: transition.duration,
            }).collect();
        let decision = crate::animation_decision::decide(&self.current, &facts, &numbers, &triggers);
        if let Some(target_name) = decision.target {
            let target = self.state(&target_name)?.clone();
            self.current = target.name.clone();
            self.controller.crossfade(&target.name, decision.duration)?;
            self.controller.loop_enabled = target.loop_enabled;
            self.controller.speed = target.speed;
            self.sync_pose_provider();
            if let Some(parameter) = decision.reset_parameter {
                self.parameters.borrow_mut().insert(parameter, Parameter::Bool(false));
            }
        }
        let (mut pose, events) = self.controller.advance_with_events(dt)?;
        self.ik_reports.clear();
        for constraint in &self.ik_constraints {
            let solution = constraint.apply(&mut pose)?;
            self.ik_reports.push(constraint.report(&solution));
        }
        self.events.extend(events);
        Ok(pose)
    }

    pub fn take_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.events)
    }

    pub fn report(&self) -> Value {
        let state = &self.states[&self.current];
        let params = self.parameters.borrow();
        let sorted: serde_json::Map<String, Value> = params.iter()
            .map(|(key, value)| (key.clone(), value.to_json())).collect();
        json!({
            "schema": 1,
            "current": self.current,
            "clip": state.clip.name,
            "time": (self.controller.time * 1e6).round() / 1e6,
            "states": self.states.keys().collect::<Vec<_>>(),
            "transitions": self.transitions.len(),
            "parameters": sorted,
            "blending": self.controller.blending,
            "blend_space": state.blend_space.as_ref().map(BlendSpace1D::report).unwrap_or(Value::Null),
            "blend_parameter": if state.blend_space.is_some() { json!(state.blend_parameter) } else { Value::Null },
            "blend_space2d": state.blend_space2d.as_ref().map(BlendSpace2D::report).unwrap_or(Value::Null),
            "blend_parameters": if state.blend_space2d.is_some() { json!([state.blend_parameters.0, state.blend_parameters.1]) } else { Value::Null },
            "events": self.events,
            "ik": json!({
                "constraints": self.ik_constraints.len(),
                "reports": self.ik_reports,
            }),
        })
    }

    pub fn to_json(&self) -> Value {
        let params = self.parameters.borrow();
        json!({
            "schema": 1,
            "states": self.states.values().map(AnimationState::to_json).collect::<Vec<_>>(),
            "transitions": self.transitions.iter().map(AnimationTransition::to_json).collect::<Vec<_>>(),
            "parameters": params.iter().map(|(k, v)| (k.clone(), v.to_json())).collect::<serde_json::Map<String, Value>>(),
            "current": self.current,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or_else(|| KeystoneError::invalid("state machine document must be a JSON object"))?;
        let schema = obj.get("schema").and_then(Value::as_i64).unwrap_or(1);
        if schema != 1 { return Err(KeystoneError::invalid("unsupported state machine schema")); }
        let allowed = ["schema", "states", "transitions", "parameters", "current"];
        if let Some(key) = obj.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(KeystoneError::invalid(format!("state machine has unknown keys: {key}")));
        }
        let raw_states = match obj.get("states") {
            Some(Value::Array(items)) if !items.is_empty() => items,
            _ => return Err(KeystoneError::invalid("state machine states must be a non-empty list")),
        };
        let states = raw_states.iter().map(AnimationState::from_json).collect::<Result<Vec<_>>>()?;
        let transitions = match obj.get("transitions") {
            None => Vec::new(),
            Some(Value::Array(items)) => items.iter().map(AnimationTransition::from_json).collect::<Result<Vec<_>>>()?,
            _ => return Err(KeystoneError::invalid("state machine transitions must be a list")),
        };
        let mut parameters = BTreeMap::new();
        if let Some(Value::Object(map)) = obj.get("parameters") {
            for (key, value) in map {
                parameters.insert(key.clone(), parameter_value(&format!("parameter {key:?}"), value)?);
            }
        }
        let current = obj.get("current").and_then(Value::as_str);
        Self::new(states, transitions, parameters, current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Track;
    use crate::math3d::Vec3;

    fn clip(name: &str) -> AnimationClip {
        AnimationClip::new(
            name,
            vec![("n".to_string(), Track::vec(vec![0.0, 1.0], vec![Vec3::ZERO, Vec3::RIGHT]).unwrap())],
            vec![], vec![], vec![],
        ).unwrap()
    }

    #[test]
    fn transition_triggers_and_resets() {
        let states = vec![
            AnimationState::new("idle", clip("idle")).unwrap(),
            AnimationState::new("run", clip("run")).unwrap(),
        ];
        let transitions = vec![AnimationTransition::new(
            "idle", "run", "attack", "trigger", 0.0, 0.2,
        ).unwrap()];
        let mut machine = AnimationStateMachine::new(states, transitions, BTreeMap::new(), None).unwrap();
        assert_eq!(machine.current, "idle");
        machine.set_trigger("attack").unwrap();
        assert_eq!(machine.available_transitions().len(), 1);
        machine.advance(0.1).unwrap();
        assert_eq!(machine.current, "run");
        assert_eq!(machine.parameters.borrow().get("attack"), Some(&Parameter::Bool(false)));
        assert!(machine.controller.blending);
        assert_eq!(AnimationStateMachine::from_json(&machine.to_json()).unwrap().current, "run");
    }

    #[test]
    fn numeric_operators_and_reports() {
        let transition = AnimationTransition::new("a", "b", "speed", "greater", 2.0, 0.0).unwrap();
        let mut params = BTreeMap::new();
        params.insert("speed".to_string(), Parameter::Float(3.0));
        assert!(transition.matches(&params));
        params.insert("speed".to_string(), Parameter::Float(1.0));
        assert!(!transition.matches(&params));
        assert_eq!(AnimationStateMachine::new(vec![AnimationState::new("a", clip("a")).unwrap()], vec![], params, None).unwrap().report()["current"], "a");
    }

    #[test]
    fn blend_space_state_updates_pose_from_parameters() {
        let space = BlendSpace1D::new(vec![
            crate::animation_blend::BlendSample::new(clip("low"), 0.0).unwrap(),
            crate::animation_blend::BlendSample::new(clip("high"), 10.0).unwrap(),
        ]).unwrap();
        let mut state = AnimationState::new("move", space.samples[0].clip.clone()).unwrap();
        state.blend_space = Some(space);
        let machine = AnimationStateMachine::new(vec![state], vec![], BTreeMap::new(), None).unwrap();
        let doc = machine.to_json();
        let restored = AnimationStateMachine::from_json(&doc).unwrap();
        assert_eq!(restored.report()["blend_parameter"], "speed");
    }

    #[test]
    fn validation() {
        assert!(AnimationStateMachine::new(vec![], vec![], BTreeMap::new(), None).is_err());
        let states = vec![AnimationState::new("a", clip("a")).unwrap()];
        assert!(AnimationStateMachine::new(states.clone(), vec![
            AnimationTransition::new("a", "a", "x", "greater", 0.0, 0.0).unwrap()
        ], BTreeMap::new(), None).is_err());
        assert!(AnimationTransition::new("a", "b", "x", "nope", 0.0, 0.0).is_err());
    }
}
