//! Deterministic client prediction and authoritative reconciliation contracts.

use keystone::KeystoneError;
use keystone::netcode::prediction::{
    PredictionClient, Predictor, MAX_PREDICTION_INPUTS,
};
use keystone::netcode::{Packet, MAX_PAYLOAD_BYTES};
use keystone::netcode::replication::Snapshot;

fn invalid(message: &str) -> KeystoneError {
    KeystoneError::invalid(message)
}

fn read_f64(bytes: &[u8]) -> f64 {
    let mut value = [0u8; 8];
    value.copy_from_slice(bytes);
    f64::from_le_bytes(value)
}

fn input(vx: f64, vy: f64) -> Vec<u8> {
    let mut payload = Vec::with_capacity(16);
    payload.extend_from_slice(&vx.to_le_bytes());
    payload.extend_from_slice(&vy.to_le_bytes());
    payload
}

#[derive(Debug)]
struct TranslationPredictor;

impl Predictor for TranslationPredictor {
    fn predict(&self, state: &Snapshot, input: &[u8]) -> keystone::Result<Snapshot> {
        if state.values.len() != 4 || input.len() != 16 {
            return Err(invalid("translation predictor received invalid state or input"));
        }
        let tick = state.tick.checked_add(1)
            .ok_or_else(|| invalid("prediction tick exhausted"))?;
        let vx = read_f64(&input[..8]);
        let vy = read_f64(&input[8..]);
        Ok(Snapshot::new(tick, vec![
            state.values[0] + vx,
            state.values[1] + vy,
            vx,
            vy,
        ])?)
    }
}

fn new_client(capacity: usize) -> PredictionClient {
    PredictionClient::new(7, capacity, TranslationPredictor).unwrap()
}

fn initial(tick: u32, values: Vec<f64>) -> Snapshot {
    Snapshot::new(tick, values).unwrap()
}

#[test]
fn prediction_emits_ordered_input_packets_and_advances_state() {
    let mut client = new_client(4);
    assert!(client.submit_input(input(1.0, 0.0)).is_err());
    assert!(client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap());

    let first = client.submit_input(input(2.0, 0.0)).unwrap();
    assert_eq!(first, Packet::Input {
        client_id: 7,
        tick: 1,
        sequence: 0,
        payload: input(2.0, 0.0),
    });
    assert_eq!(Packet::decode(&first.encode().unwrap()).unwrap(), first);
    assert_eq!(client.predicted().unwrap(), &initial(1, vec![2.0, 0.0, 2.0, 0.0]));

    let second = client.submit_input(input(0.0, 3.0)).unwrap();
    assert_eq!(second, Packet::Input {
        client_id: 7,
        tick: 2,
        sequence: 1,
        payload: input(0.0, 3.0),
    });
    assert_eq!(client.predicted().unwrap(), &initial(2, vec![2.0, 3.0, 0.0, 3.0]));
    assert_eq!(client.pending_len(), 2);
    assert_eq!(client.pending_inputs(), vec![first.clone(), second.clone()]);
}

#[test]
fn reconciliation_replays_unacknowledged_inputs_deterministically() {
    let mut first = new_client(4);
    let mut second = new_client(4);
    for client in [&mut first, &mut second] {
        client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
        client.submit_input(input(2.0, 0.0)).unwrap();
        client.submit_input(input(0.0, 3.0)).unwrap();
    }
    let authoritative = initial(1, vec![10.0, 5.0, 2.0, 0.0]);
    assert!(first.reconcile(authoritative.clone()).unwrap());
    assert!(second.reconcile(authoritative).unwrap());
    assert_eq!(first.predicted(), second.predicted());
    assert_eq!(first.predicted().unwrap(), &initial(2, vec![10.0, 8.0, 0.0, 3.0]));
    assert_eq!(first.confirmed().unwrap(), &initial(1, vec![10.0, 5.0, 2.0, 0.0]));
    assert_eq!(first.pending_len(), 1);
    assert_eq!(first.pending_inputs(), vec![Packet::Input {
        client_id: 7,
        tick: 2,
        sequence: 1,
        payload: input(0.0, 3.0),
    }]);
}

#[test]
fn stale_duplicate_and_conflicting_snapshots_are_handled_explicitly() {
    let mut client = new_client(3);
    client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
    let authoritative = initial(1, vec![1.0, 0.0, 0.0, 0.0]);
    assert!(client.reconcile(authoritative.clone()).unwrap());
    assert!(!client.reconcile(initial(0, vec![99.0, 0.0, 0.0, 0.0])).unwrap());
    assert!(!client.reconcile(authoritative.clone()).unwrap());
    assert!(client.reconcile(initial(1, vec![2.0, 0.0, 0.0, 0.0])).is_err());
    assert_eq!(client.confirmed().unwrap(), &authoritative);
}

#[test]
fn newer_server_snapshot_snaps_forward_and_drops_confirmed_inputs() {
    let mut client = new_client(4);
    client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
    client.submit_input(input(1.0, 0.0)).unwrap();
    client.submit_input(input(1.0, 0.0)).unwrap();
    let authoritative = initial(3, vec![30.0, 0.0, 0.0, 0.0]);
    assert!(client.reconcile(authoritative.clone()).unwrap());
    assert_eq!(client.predicted().unwrap(), &authoritative);
    assert_eq!(client.pending_len(), 0);
}

#[test]
fn prediction_horizon_and_tick_exhaustion_are_bounded() {
    let mut client = new_client(2);
    client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
    client.submit_input(input(1.0, 0.0)).unwrap();
    client.submit_input(input(1.0, 0.0)).unwrap();
    assert!(client.submit_input(input(1.0, 0.0)).is_err());
    assert_eq!(client.pending_len(), 2);
    assert_eq!(client.predicted().unwrap().tick, 2);
    assert!(PredictionClient::new(7, 0, TranslationPredictor).is_err());
    assert!(PredictionClient::new(
        7,
        MAX_PREDICTION_INPUTS + 1,
        TranslationPredictor,
    ).is_err());

    let mut exhausted = new_client(1);
    exhausted.reconcile(initial(u32::MAX, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
    assert!(exhausted.submit_input(input(1.0, 0.0)).is_err());
    assert_eq!(exhausted.pending_len(), 0);
    assert_eq!(exhausted.predicted().unwrap().tick, u32::MAX);
}

#[derive(Debug)]
struct InvalidPredictor(&'static str);

impl Predictor for InvalidPredictor {
    fn predict(&self, _state: &Snapshot, _input: &[u8]) -> keystone::Result<Snapshot> {
        match self.0 {
            "fail" => Err(invalid("predictor failed")),
            "tick" => Ok(Snapshot::new(0, vec![0.0, 0.0, 0.0, 0.0]).unwrap()),
            "shape" => Ok(Snapshot::new(1, vec![0.0, 0.0, 0.0]).unwrap()),
            "finite" => Ok(Snapshot { tick: 1, values: vec![f64::NAN, 0.0, 0.0, 0.0] }),
            other => Err(invalid(other)),
        }
    }
}

#[test]
fn predictor_failures_and_invalid_outputs_are_transactional() {
    for mode in ["fail", "tick", "shape", "finite"] {
        let mut client = PredictionClient::new(1, 2, InvalidPredictor(mode)).unwrap();
        let start = initial(0, vec![0.0, 0.0, 0.0, 0.0]);
        client.reconcile(start.clone()).unwrap();
        assert!(client.submit_input(input(1.0, 0.0)).is_err(), "{mode}");
        assert_eq!(client.predicted().unwrap(), &start);
        assert_eq!(client.pending_len(), 0);
    }
}

#[derive(Debug)]
struct RejectAuthoritativePosition;

impl Predictor for RejectAuthoritativePosition {
    fn predict(&self, state: &Snapshot, input: &[u8]) -> keystone::Result<Snapshot> {
        if state.values.first() == Some(&99.0) {
            return Err(invalid("authoritative position cannot be replayed"));
        }
        TranslationPredictor.predict(state, input)
    }
}

#[test]
fn replay_failure_leaves_confirmed_and_predicted_state_unchanged() {
    let mut client = PredictionClient::new(1, 3, RejectAuthoritativePosition).unwrap();
    client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
    client.submit_input(input(1.0, 0.0)).unwrap();
    client.submit_input(input(1.0, 0.0)).unwrap();
    let predicted = client.predicted().unwrap().clone();
    assert!(client.reconcile(initial(1, vec![99.0, 0.0, 0.0, 0.0])).is_err());
    assert_eq!(client.predicted().unwrap(), &predicted);
    assert_eq!(client.confirmed().unwrap().tick, 0);
    assert_eq!(client.pending_len(), 2);
}

#[test]
fn authoritative_shape_changes_and_oversized_inputs_are_rejected() {
    let mut client = new_client(2);
    client.reconcile(initial(0, vec![0.0, 0.0, 0.0, 0.0])).unwrap();
    assert!(client.reconcile(initial(1, vec![1.0, 2.0, 3.0])).is_err());
    assert_eq!(client.confirmed().unwrap().tick, 0);
    assert!(client.submit_input(vec![0u8; MAX_PAYLOAD_BYTES + 1]).is_err());
    assert_eq!(client.predicted().unwrap().tick, 0);
    assert_eq!(client.pending_len(), 0);
}
