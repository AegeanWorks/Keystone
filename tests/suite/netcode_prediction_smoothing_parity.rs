//! Deterministic render-only prediction correction smoothing contracts.

use keystone::netcode::prediction::PredictionClient;
use keystone::netcode::replication::Snapshot;

struct Move;

impl keystone::netcode::prediction::Predictor for Move {
    fn predict(
        &self,
        state: &Snapshot,
        input: &[u8],
    ) -> keystone::Result<Snapshot> {
        if input.len() != 8 || state.values.len() != 1 {
            return Err(keystone::KeystoneError::invalid("bad move input"));
        }
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(input);
        let delta = f64::from_le_bytes(bytes);
        Ok(Snapshot::new(
            state.tick.checked_add(1).unwrap(),
            vec![state.values[0] + delta],
        )?)
    }
}

fn client(smoothing: Option<f64>) -> PredictionClient {
    let mut client = PredictionClient::new(7, 4, Move).unwrap();
    if let Some(smoothing) = smoothing {
        client = client.with_smoothing(smoothing).unwrap();
    }
    client.reconcile(Snapshot::new(0, vec![0.0]).unwrap()).unwrap();
    client.submit_input(2.0_f64.to_le_bytes().to_vec()).unwrap();
    client.reconcile(Snapshot::new(1, vec![10.0]).unwrap()).unwrap();
    client
}

#[test]
fn smoothing_factor_is_validated() {
    for invalid in [-0.1, 1.1, f64::NAN] {
        assert!(PredictionClient::new(1, 2, Move).unwrap().with_smoothing(invalid).is_err());
    }
    assert!(PredictionClient::new(1, 2, Move).unwrap().with_smoothing(0.5).is_ok());
}

#[test]
fn default_prediction_snap_is_unchanged() {
    let client = client(None);
    assert_eq!(client.predicted().unwrap(), &Snapshot::new(1, vec![10.0]).unwrap());
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![10.0]).unwrap()));
}

#[test]
fn correction_is_visible_then_decays_over_render_steps() {
    let mut client = client(Some(0.5));
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![2.0]).unwrap()));
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![2.0]).unwrap()));
    client.decay_correction();
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![6.0]).unwrap()));
    client.decay_correction();
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![8.0]).unwrap()));
    client.decay_correction();
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![9.0]).unwrap()));
}

#[test]
fn zero_smoothing_snaps_immediately() {
    let mut client = client(Some(0.0));
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![10.0]).unwrap()));
    client.decay_correction();
    assert_eq!(client.render_state().unwrap(), Some(Snapshot::new(1, vec![10.0]).unwrap()));
}

#[test]
fn smoothing_is_deterministic_and_does_not_change_pending_inputs() {
    let mut first = client(Some(0.25));
    let mut second = client(Some(0.25));
    for _ in 0..5 {
        assert_eq!(first.render_state().unwrap(), second.render_state().unwrap());
        assert_eq!(first.pending_inputs(), second.pending_inputs());
        first.decay_correction();
        second.decay_correction();
    }
    assert_eq!(first.predicted(), second.predicted());
    assert_eq!(first.confirmed(), second.confirmed());
}
