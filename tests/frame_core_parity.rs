//! Failing-first tests for the pure frame-decision core (no clock, no ECS).

use keystone::frame_core::{
    decide, FrameDecision, FrameEvent, FrameState,
};
use keystone::replay::FIXED_STEP;

#[test]
fn tick_produces_a_deterministic_step_and_advances_state() {
    let state = FrameState::new();
    let decision = decide(&state, FrameEvent::Tick);
    assert_eq!(decision, FrameDecision {
        dt: FIXED_STEP,
        step: true,
        frame: 1,
        time: FIXED_STEP,
        pause: false,
    });

    let next = state.apply(&decision);
    assert_eq!(next.frame(), 1);
    assert!((next.time() - FIXED_STEP).abs() < 1e-12);
    assert_eq!(decide(&next, FrameEvent::Tick).frame, 2);
}

#[test]
fn time_scale_changes_dt_but_not_frame_count() {
    let scaled = FrameState::new().with_scale(2.0);
    let decision = decide(&scaled, FrameEvent::Tick);
    assert!((decision.dt - 2.0 * FIXED_STEP).abs() < 1e-12);
    assert_eq!(decision.frame, 1);
    assert!((decision.time - 2.0 * FIXED_STEP).abs() < 1e-12);
    assert!(FrameState::new().with_scale(-1.0).scale() > 0.0, "scale must stay positive");
}

#[test]
fn pause_and_resume_are_explicit_events() {
    let paused = decide(&FrameState::new(), FrameEvent::Pause);
    assert!(!paused.step);
    assert_eq!(paused.frame, 0);
    assert!(paused.pause);
    let paused_state = FrameState::new().apply(&paused);
    assert!(paused_state.paused());

    // A paused tick produces no simulation work and does not advance time.
    let idle_tick = decide(&paused_state, FrameEvent::Tick);
    assert!(!idle_tick.step);
    assert_eq!(idle_tick.frame, 0);

    let resume = decide(&paused_state, FrameEvent::Resume);
    assert!(!resume.step, "resuming is a mode change, not a simulation step");
    assert!(!resume.pause);
    let resumed = paused_state.apply(&resume);
    assert!(!resumed.paused());
    assert!(decide(&resumed, FrameEvent::Tick).step);
}

#[test]
fn core_is_total_deterministic_and_cheap() {
    let start = std::time::Instant::now();
    let mut a = FrameState::new();
    let mut b = FrameState::new();
    for _ in 0..10_000 {
        a = a.apply(&decide(&a, FrameEvent::Tick));
        b = b.apply(&decide(&b, FrameEvent::Tick));
    }
    assert_eq!(a, b);
    assert!(start.elapsed().as_secs_f64() < 2.0, "frame decisions must be cheap");
    assert_eq!(decide(&a, FrameEvent::Pause).time, a.time());
}
