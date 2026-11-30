//! Failing-first tests for the pure camera-path playback clock core.

use keystone::camera_path_core::{PlaybackEvent, PlaybackState, transition}; // aikit:allow-secret -- Rust module path, not a credential

fn state(time: f64, done: bool) -> PlaybackState { PlaybackState { time, done } }

#[test]
fn advance_loops_or_clamps_and_sets_done() {
    let looping = transition(state(1.0, false), PlaybackEvent::Advance {
        dt: 0.5, speed: 2.0, duration: 2.0, loop_enabled: true,
    }).unwrap();
    assert!((looping.time - 0.0).abs() < 1e-12, "1 + 2*0.5 wraps to 0 over duration 2");
    assert!(!looping.done);

    let bounded = transition(state(1.0, false), PlaybackEvent::Advance {
        dt: 2.0, speed: 1.0, duration: 2.0, loop_enabled: false,
    }).unwrap();
    assert!((bounded.time - 2.0).abs() < 1e-12);
    assert!(bounded.done);
}

#[test]
fn seek_and_reset_use_the_same_rules() {
    let seek = transition(state(0.0, false), PlaybackEvent::Seek {
        time: 9.0, duration: 4.0, loop_enabled: true,
    }).unwrap();
    assert!((seek.time - 1.0).abs() < 1e-12);
    assert!(!seek.done);

    let clamped = transition(state(0.0, false), PlaybackEvent::Seek {
        time: 9.0, duration: 4.0, loop_enabled: false,
    }).unwrap();
    assert!((clamped.time - 4.0).abs() < 1e-12);
    assert!(clamped.done);

    let reset = transition(clamped, PlaybackEvent::Reset).unwrap();
    assert_eq!(reset, state(0.0, false));
}

#[test]
fn invalid_events_are_typed_rejections() {
    assert!(transition(state(0.0, false), PlaybackEvent::Advance {
        dt: -1.0, speed: 1.0, duration: 2.0, loop_enabled: false,
    }).is_err());
    assert!(transition(state(0.0, false), PlaybackEvent::Seek {
        time: -1.0, duration: 2.0, loop_enabled: false,
    }).is_err());
    assert!(transition(state(0.0, false), PlaybackEvent::Advance {
        dt: f64::NAN, speed: 1.0, duration: 2.0, loop_enabled: false,
    }).is_err());
    // A zero-length looping path keeps its time rather than dividing by zero.
    let zero = transition(state(1.5, false), PlaybackEvent::Advance {
        dt: 1.0, speed: 1.0, duration: 0.0, loop_enabled: true,
    }).unwrap();
    assert_eq!(zero, state(1.5, false));
}
