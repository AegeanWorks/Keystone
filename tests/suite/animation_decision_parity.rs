//! Failing-first tests for the pure animation state-transition decision core.

use keystone::animation_decision::{decide, Decision, TransitionFact};
use std::collections::{BTreeMap, BTreeSet};

fn fact(target: &str, parameter: &str, operator: &str, value: f64, duration: f64) -> TransitionFact {
    TransitionFact {
        source: "idle".to_string(), target: target.to_string(),
        parameter: parameter.to_string(), operator: operator.to_string(),
        value, duration,
    }
}

#[test]
fn greater_and_less_pick_the_first_matching_transition() {
    let transitions = vec![
        fact("run", "speed", "greater", 1.0, 0.2),
        fact("walk", "speed", "less", 2.0, 0.3),
    ];
    let mut numbers = BTreeMap::new();
    numbers.insert("speed".to_string(), 2.5);
    let decision = decide("idle", &transitions, &numbers, &BTreeSet::new());
    assert_eq!(decision.target.as_deref(), Some("run"));
    assert!((decision.duration - 0.2).abs() < 1e-12);

    numbers.insert("speed".to_string(), 0.5);
    let decision = decide("idle", &transitions, &numbers, &BTreeSet::new());
    assert_eq!(decision.target.as_deref(), Some("walk"));
}

#[test]
fn triggers_use_the_boolean_fact_set() {
    let transitions = vec![fact("attack", "attack", "trigger", 0.0, 0.1)];
    let none = decide("idle", &transitions, &BTreeMap::new(), &BTreeSet::new());
    assert_eq!(none, Decision::none());
    let mut triggers = BTreeSet::new();
    triggers.insert("attack".to_string());
    let fired = decide("idle", &transitions, &BTreeMap::new(), &triggers);
    assert_eq!(fired.target.as_deref(), Some("attack"));
    assert_eq!(fired.reset_parameter.as_deref(), Some("attack"));
}

#[test]
fn equality_operators_and_source_filter_are_total() {
    let transitions = vec![fact("next", "flag", "equal", 1.0, 0.5)];
    let mut numbers = BTreeMap::new();
    numbers.insert("flag".to_string(), 1.0);
    assert_eq!(decide("idle", &transitions, &numbers, &BTreeSet::new()).target.as_deref(), Some("next"));
    assert_eq!(decide("other", &transitions, &numbers, &BTreeSet::new()), Decision::none());

    let mut other = transitions.clone();
    other[0].operator = "not_equal".to_string();
    numbers.insert("flag".to_string(), 2.0);
    assert_eq!(decide("idle", &other, &numbers, &BTreeSet::new()).target.as_deref(), Some("next"));

    let empty = decide("idle", &[], &BTreeMap::new(), &BTreeSet::new());
    assert_eq!(empty, Decision::none());
}
