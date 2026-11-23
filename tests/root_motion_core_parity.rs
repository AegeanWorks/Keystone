//! Failing-first tests for the pure root-motion clock core.

use keystone::root_motion_core::{transition, MotionState, Plan};

#[test]
fn bounded_clamps_and_loops_wrap() {
    let bounded = transition(MotionState::new(1.0), 1.0, 2.0, 4.0, false).unwrap();
    assert!(bounded.non_loop);
    assert!((bounded.begin - 1.0).abs() < 1e-12);
    assert!((bounded.finish - 3.0).abs() < 1e-12);
    assert!((bounded.time - 3.0).abs() < 1e-12);

    let looping = transition(MotionState::new(1.0), 1.0, 2.0, 2.0, true).unwrap();
    assert!(!looping.non_loop);
    assert_eq!(looping.cycles, 1);
    assert!((looping.end - 1.0).abs() < 1e-12);
    assert!((looping.time - 3.0).abs() < 1e-12);
}

#[test]
fn full_cycle_marks_looped_and_bad_facts_are_rejected() {
    let plan = transition(MotionState::new(0.0), 5.0, 1.0, 2.0, true).unwrap();
    assert!(plan.looped);
    assert_eq!(plan.cycles, 2);
    assert_eq!(plan, Plan { time: 5.0, looped: true, begin: 0.0, finish: 1.0,
                            cycles: 2, end: 1.0, non_loop: false });

    assert!(transition(MotionState::new(0.0), -1.0, 1.0, 2.0, true).is_err());
    assert!(transition(MotionState::new(0.0), f64::NAN, 1.0, 2.0, true).is_err());
    assert!(transition(MotionState::new(0.0), 10000.0, 1.0, 2.0, true).is_err());
}
