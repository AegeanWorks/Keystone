//! Failing-first tests for pure cores of shake, triggers and nav-agent state.

use keystone::edge_state_cores::{nav_agent, shake, triggers};
use std::collections::BTreeSet;

#[test]
fn shake_decay_is_pure_and_bounded() {
    assert!((shake::decay(1.0, 0.5, 1.0).unwrap() - 0.5).abs() < 1e-12);
    assert!((shake::decay(0.5, 1.0, 1.0).unwrap() - 0.0).abs() < 1e-12);
    assert_eq!(shake::decay(0.0, 1.0, 1.0).unwrap(), 0.0);
    assert!(shake::decay(1.0, f64::NAN, 1.0).is_err());
}

#[test]
fn trigger_diff_is_pure() {
    let active: BTreeSet<String> = ["a".to_string(), "b".to_string()].into_iter().collect();
    let current = ["b".to_string(), "c".to_string()];
    let diff = triggers::diff(&active, &current);
    assert_eq!(diff.entered, vec!["c"]);
    assert_eq!(diff.exited, vec!["a"]);
    assert_eq!(diff.still, vec!["b"]);
}

#[test]
fn nav_goal_state_is_pure() {
    let planned = nav_agent::goal_transition(None, Some((1, 2)), false);
    assert_eq!(planned.goal, Some((1, 2)));
    assert!(planned.found);

    let unreachable = nav_agent::goal_transition(Some((1, 2)), None, false);
    assert_eq!(unreachable.goal, None);
    assert!(!unreachable.found);

    let finished = nav_agent::goal_transition(Some((3, 4)), Some((3, 4)), true);
    assert_eq!(finished.goal, None, "a finished run clears the goal");
    assert!(finished.found);
}
