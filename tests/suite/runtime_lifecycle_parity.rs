//! Failing-first tests for pure component/engine lifecycle decisions.

use keystone::runtime_lifecycle::{component, engine, ComponentState, EngineEvent, EngineState}; // aikit:allow-secret -- Rust module path, not a credential

#[test]
fn component_start_update_stop_are_typed() {
    let idle = ComponentState::default();
    let started = component::start(&idle, &[0, 2]).unwrap();
    assert!(started.running);
    assert_eq!(started.started, vec![0, 2]);
    assert_eq!(started.frame, 0);

    let updated = component::update(&started, 0.5, &[0, 1, 2], &[1]).unwrap();
    assert_eq!(updated.state.frame, 1);
    assert_eq!(updated.late_starts, vec![1]);
    assert_eq!(updated.update_count, 1);

    let stopped = component::stop(&updated.state, &[0, 2]).unwrap();
    assert!(!stopped.state.running);
    assert!(stopped.state.started.is_empty());
    assert_eq!(stopped.stop_count, 2);
}

#[test]
fn component_guards_are_typed_not_panics() {
    let idle = ComponentState::default();
    assert!(component::update(&idle, 0.1, &[], &[]).is_err());
    assert!(component::stop(&idle, &[]).is_err());
    let running = component::start(&idle, &[]).unwrap();
    assert!(component::start(&running, &[]).is_err());
    assert!(component::update(&running, -0.1, &[], &[]).is_err());
    assert!(component::update(&running, f64::NAN, &[], &[]).is_err());
}

#[test]
fn engine_pause_and_tick_decisions_are_pure() {
    let initial = EngineState::default();
    let tick = engine::transition(initial, EngineEvent::Tick, 1.0 / 60.0);
    assert!(tick.run_systems);
    assert_eq!(tick.frames, 1);
    assert!((tick.time - 1.0 / 60.0).abs() < 1e-12);

    let paused = engine::transition(tick.state, EngineEvent::TogglePause, 1.0 / 60.0);
    assert!(paused.state.paused);
    assert!(!paused.run_systems);
    let idle_tick = engine::transition(paused.state, EngineEvent::Tick, 1.0 / 60.0);
    assert!(!idle_tick.run_systems);
    assert_eq!(idle_tick.frames, paused.frames);

    let resumed = engine::transition(idle_tick.state, EngineEvent::Resume, 1.0 / 60.0);
    assert!(!resumed.state.paused);
    assert!(!resumed.run_systems, "resume is a mode change, not a tick");
    let tick = engine::transition(resumed.state, EngineEvent::Tick, 1.0 / 60.0);
    assert_eq!(tick.frames, 2);
}
