//! Failing-first tests for the pure project load/export lifecycle (no I/O).

use keystone::project_lifecycle::{
    next_action, transition, LifecycleAction, LifecycleEvent, LifecycleState,
};

#[test]
fn happy_path_drives_export_to_completion() {
    let mut state = LifecycleState::Idle;
    assert_eq!(next_action(&state), LifecycleAction::Load);

    state = transition(state, LifecycleEvent::Loaded);
    assert_eq!(next_action(&state), LifecycleAction::Validate);

    state = transition(state, LifecycleEvent::Validated { ok: true });
    assert_eq!(next_action(&state), LifecycleAction::CheckTarget);

    state = transition(state, LifecycleEvent::TargetChecked {
        differs: true, empty_or_forced: true,
    });
    assert_eq!(next_action(&state), LifecycleAction::Copy);

    state = transition(state, LifecycleEvent::Copied);
    assert_eq!(next_action(&state), LifecycleAction::Hash);

    state = transition(state, LifecycleEvent::Hashed);
    assert_eq!(next_action(&state), LifecycleAction::WriteManifest);

    state = transition(state, LifecycleEvent::Written);
    assert_eq!(state, LifecycleState::Exported);
    assert_eq!(next_action(&state), LifecycleAction::Done);
}

#[test]
fn validation_failure_is_typed_and_terminal() {
    let state = transition(LifecycleState::Loaded, LifecycleEvent::Validated { ok: false });
    assert!(matches!(state, LifecycleState::Failed(_)));
    assert_eq!(next_action(&state), LifecycleAction::Fail);
    assert!(state.rejection().unwrap().contains("validation"));
}

#[test]
fn illegal_targets_are_rejected_with_reasons() {
    let same = transition(LifecycleState::Validated, LifecycleEvent::TargetChecked {
        differs: false, empty_or_forced: true,
    });
    assert!(same.rejection().unwrap().contains("differ"));

    let occupied = transition(LifecycleState::Validated, LifecycleEvent::TargetChecked {
        differs: true, empty_or_forced: false,
    });
    assert!(occupied.rejection().unwrap().contains("force"));
}

#[test]
fn io_failure_and_reset_are_explicit() {
    let failed = transition(LifecycleState::Copied, LifecycleEvent::Fail("disk full".into()));
    assert_eq!(failed.rejection(), Some("disk full"));
    let retried = transition(failed, LifecycleEvent::Reset);
    assert_eq!(retried, LifecycleState::Idle);
    assert_eq!(next_action(&retried), LifecycleAction::Load);
}

#[test]
fn core_is_total_deterministic_and_cheap() {
    let states = [
        LifecycleState::Idle,
        LifecycleState::Loaded,
        LifecycleState::Validated,
        LifecycleState::TargetReady,
        LifecycleState::Copied,
        LifecycleState::Hashed,
        LifecycleState::Exported,
        LifecycleState::Failed("x".into()),
    ];
    let events = [
        LifecycleEvent::Loaded,
        LifecycleEvent::Validated { ok: true },
        LifecycleEvent::Validated { ok: false },
        LifecycleEvent::TargetChecked { differs: true, empty_or_forced: true },
        LifecycleEvent::Copied,
        LifecycleEvent::Hashed,
        LifecycleEvent::Written,
        LifecycleEvent::Fail("y".into()),
        LifecycleEvent::Reset,
    ];
    let start = std::time::Instant::now();
    for _ in 0..1_000 {
        for state in &states {
            for event in &events {
                let next = transition(state.clone(), event.clone());
                let _ = next_action(&next);
                let _ = next.to_json();
            }
        }
    }
    assert!(start.elapsed().as_secs_f64() < 5.0, "lifecycle transitions must be cheap");
}
