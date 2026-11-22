//! Pure functional core for animation state-machine transition selection.
//!
//! No clips, no controller, no parameter cells: the shell copies the current
//! parameter values into plain facts, asks which transition should fire, and
//! performs the crossfade / trigger reset itself. See
//! `reports/keystone-architecture-audit-2026-11-22.md`.

use std::collections::{BTreeMap, BTreeSet};

/// A transition as plain data. `source` is already filtered by the shell only
/// for reporting; `decide` checks it itself so the core is self-contained.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionFact {
    pub source: String,
    pub target: String,
    pub parameter: String,
    pub operator: String,
    pub value: f64,
    pub duration: f64,
}

/// Pure result. `target: None` means stay in the current state.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub target: Option<String>,
    pub duration: f64,
    pub operator: String,
    pub parameter: String,
    pub reset_parameter: Option<String>,
}

impl Decision {
    pub fn none() -> Self {
        Self {
            target: None, duration: 0.0, operator: String::new(),
            parameter: String::new(), reset_parameter: None,
        }
    }
}

fn matches(transition: &TransitionFact, numbers: &BTreeMap<String, f64>,
           triggers: &BTreeSet<String>) -> bool {
    if transition.operator == "trigger" {
        return triggers.contains(&transition.parameter);
    }
    let actual = numbers.get(&transition.parameter).copied().unwrap_or(0.0);
    match transition.operator.as_str() {
        "greater" => actual > transition.value,
        "less" => actual < transition.value,
        "equal" => actual == transition.value,
        _ => actual != transition.value,
    }
}

/// Total, deterministic selection: the first declared matching transition from
/// `current` wins, exactly as the previous inline loop did.
pub fn decide(current: &str, transitions: &[TransitionFact],
              numbers: &BTreeMap<String, f64>, triggers: &BTreeSet<String>) -> Decision {
    for transition in transitions {
        if transition.source == current && matches(transition, numbers, triggers) {
            return Decision {
                target: Some(transition.target.clone()),
                duration: transition.duration,
                operator: transition.operator.clone(),
                parameter: transition.parameter.clone(),
                reset_parameter: if transition.operator == "trigger" {
                    Some(transition.parameter.clone())
                } else {
                    None
                },
            };
        }
    }
    Decision::none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_is_total_for_any_operator() {
        let transitions = vec![TransitionFact {
            source: "a".into(), target: "b".into(), parameter: "x".into(),
            operator: "unknown".into(), value: 0.0, duration: 0.1,
        }];
        for operator in ["greater", "less", "equal", "not_equal", "trigger", "unknown"] {
            let mut t = transitions[0].clone();
            t.operator = operator.to_string();
            let _ = decide("a", &[t], &BTreeMap::new(), &BTreeSet::new());
        }
    }
}
