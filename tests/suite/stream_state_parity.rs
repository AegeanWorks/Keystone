//! Failing-first tests for the pure streaming state machine (no I/O).

use keystone::stream_state::{
    next_action, transition, StreamAction, StreamEvent, StreamState,
};

#[test]
fn full_happy_path_is_total() {
    let mut state = StreamState::Idle;
    assert_eq!(state, StreamState::Idle);

    state = transition(state, StreamEvent::Request(7));
    assert_eq!(state, StreamState::Queued(7));
    assert_eq!(next_action(state.clone()), StreamAction::BeginLoad(7));

    state = transition(state, StreamEvent::Begin);
    assert_eq!(state, StreamState::Loading(7));
    assert_eq!(next_action(state.clone()), StreamAction::Wait);

    state = transition(state, StreamEvent::Complete);
    assert_eq!(state, StreamState::Ready(7));
    assert_eq!(next_action(state.clone()), StreamAction::None);

    state = transition(state, StreamEvent::Release);
    assert_eq!(state, StreamState::Idle);
}

#[test]
fn failure_is_explicit_and_not_retried_until_release() {
    let state = transition(StreamState::Queued(3), StreamEvent::Fail("bad asset".into()));
    assert_eq!(state, StreamState::Failed(3, "bad asset".into()));
    assert_eq!(next_action(state.clone()), StreamAction::None);
    assert_eq!(transition(state.clone(), StreamEvent::Request(9)), state,
               "a failed slot must not accept new work before Release");
    assert_eq!(transition(state.clone(), StreamEvent::Begin), state,
               "a failed slot must not restart loading implicitly");
    assert_eq!(transition(state, StreamEvent::Release), StreamState::Idle);
}

#[test]
fn duplicate_requests_and_stray_events_are_inert() {
    let queued = StreamState::Queued(1);
    assert_eq!(transition(queued.clone(), StreamEvent::Request(2)), queued);
    assert_eq!(transition(StreamState::Loading(1), StreamEvent::Request(2)), StreamState::Loading(1));
    assert_eq!(transition(StreamState::Idle, StreamEvent::Begin), StreamState::Idle);
    assert_eq!(transition(StreamState::Idle, StreamEvent::Complete), StreamState::Idle);
    assert_eq!(transition(StreamState::Ready(1), StreamEvent::Complete), StreamState::Ready(1));
    assert_eq!(transition(StreamState::Ready(1), StreamEvent::Request(2)), StreamState::Ready(1));
}

#[test]
fn shell_drives_core_with_io_only_at_the_edge() {
    use keystone::stream_state::AssetStream;

    let dir = std::env::temp_dir().join(format!("keystone_stream_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("asset.txt");
    std::fs::write(&path, "payload").unwrap();

    let mut stream: AssetStream<String> = AssetStream::new();
    stream.request(1, &path);
    assert_eq!(stream.state(), &StreamState::Queued(1));
    assert_eq!(stream.pump(|path| Ok(std::fs::read_to_string(path)?)), 1);
    assert_eq!(stream.state(), &StreamState::Loading(1));
    assert_eq!(stream.pump(|path| Ok(std::fs::read_to_string(path)?)), 1);
    assert_eq!(stream.state(), &StreamState::Ready(1));
    assert!(stream.report()["state"]["state"].as_str().unwrap() == "ready");
    stream.release();
    assert_eq!(stream.state(), &StreamState::Idle);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn transitions_are_deterministic_and_cheap() {
    let start = std::time::Instant::now();
    for _ in 0..100_000 {
        let state = transition(StreamState::Idle, StreamEvent::Request(1));
        let state = transition(state, StreamEvent::Begin);
        let state = transition(state, StreamEvent::Complete);
        assert_eq!(state, StreamState::Ready(1));
    }
    assert!(start.elapsed().as_secs_f64() < 5.0, "pure transitions must be cheap");
}
