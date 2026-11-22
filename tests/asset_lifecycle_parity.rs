//! Failing-first tests for the pure asset-lifecycle core (no filesystem, no I/O).

use keystone::asset_lifecycle::{next_action, summarize, transition, LifecycleAction, LoadEvent, LoadPhase};

#[test]
fn happy_path_queued_ready_released() {
    let mut phase = LoadPhase::Queued;
    assert_eq!(next_action(&phase), LifecycleAction::Load);
    phase = transition(phase, LoadEvent::Resolved);
    assert_eq!(phase, LoadPhase::Ready);
    assert_eq!(next_action(&phase), LifecycleAction::None);
    phase = transition(phase, LoadEvent::Released);
    assert_eq!(phase, LoadPhase::Untracked);
}

#[test]
fn failure_is_explicit_and_not_retried_until_release() {
    let failed = transition(LoadPhase::Queued, LoadEvent::Failed("corrupt".into()));
    assert_eq!(failed, LoadPhase::Failed("corrupt".into()));
    assert_eq!(next_action(&failed), LifecycleAction::None);
    assert_eq!(transition(failed.clone(), LoadEvent::Resolved), failed,
               "a failed load must not become ready implicitly");
    assert_eq!(transition(failed, LoadEvent::Released), LoadPhase::Untracked);
}

#[test]
fn stray_events_are_inert_and_transitions_are_total() {
    let states = [LoadPhase::Untracked, LoadPhase::Queued, LoadPhase::Ready,
                  LoadPhase::Failed("x".into())];
    let events = [LoadEvent::Queued, LoadEvent::Resolved,
                  LoadEvent::Failed("y".into()), LoadEvent::Released];
    for state in states {
        for event in events.clone() {
            let next = transition(state.clone(), event);
            let _ = next_action(&next);
        }
    }
    assert_eq!(transition(LoadPhase::Ready, LoadEvent::Queued), LoadPhase::Ready);
    assert_eq!(transition(LoadPhase::Untracked, LoadEvent::Resolved), LoadPhase::Untracked);
}

#[test]
fn summarize_is_pure_and_cheap() {
    let states = [LoadPhase::Queued, LoadPhase::Ready, LoadPhase::Ready,
                  LoadPhase::Failed("x".into())];
    let started = std::time::Instant::now();
    for _ in 0..10_000 {
        let report = summarize(&states);
        assert_eq!(report["total"], 4);
        assert_eq!(report["queued"], 1);
        assert_eq!(report["ready"], 2);
        assert_eq!(report["failed"], 1);
    }
    assert!(started.elapsed().as_secs_f64() < 3.0, "pure summary must be cheap");
}
