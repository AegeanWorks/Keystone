//! Deterministic client prediction and authoritative input replay.
//!
//! Games supply a pure [`Predictor`] for their numeric state. The client emits
//! ordinary [`Packet::Input`] datagrams while predicting one fixed tick ahead,
//! then replays bounded unacknowledged inputs over each newer authoritative
//! [`Snapshot`]. Validation completes before any client state is mutated.

use super::{validate_payload, Packet};
use crate::error::{KeystoneError, Result};
use crate::netcode::replication::Snapshot;
use std::collections::BTreeMap;

pub const MAX_PREDICTION_INPUTS: usize = 120;

/// Pure fixed-step state transition supplied by the game.
pub trait Predictor: Send + Sync {
    fn predict(&self, state: &Snapshot, input: &[u8]) -> Result<Snapshot>;
}

#[derive(Debug, Clone)]
struct InputRecord {
    sequence: u32,
    payload: Vec<u8>,
}

/// Client timeline with bounded unacknowledged input history.
pub struct PredictionClient {
    client_id: u64,
    capacity: usize,
    predictor: Box<dyn Predictor>,
    confirmed: Option<Snapshot>,
    predicted: Option<Snapshot>,
    inputs: BTreeMap<u32, InputRecord>,
    next_sequence: u32,
    smoothing: f64,
    correction: Option<Vec<f64>>,
}

impl PredictionClient {
    pub fn new(
        client_id: u64,
        capacity: usize,
        predictor: impl Predictor + 'static,
    ) -> Result<Self> {
        if capacity == 0 || capacity > MAX_PREDICTION_INPUTS {
            return Err(KeystoneError::invalid("prediction input capacity is invalid"));
        }
        Ok(Self {
            client_id,
            capacity,
            predictor: Box::new(predictor),
            confirmed: None,
            predicted: None,
            inputs: BTreeMap::new(),
            next_sequence: 0,
            smoothing: 0.0,
            correction: None,
        })
    }

    /// Enable deterministic render-only smoothing of reconciliation corrections.
    pub fn with_smoothing(mut self, smoothing: f64) -> Result<Self> {
        if !smoothing.is_finite() || !(0.0..=1.0).contains(&smoothing) {
            return Err(KeystoneError::invalid("prediction smoothing must be in [0, 1]"));
        }
        self.smoothing = smoothing;
        if smoothing == 0.0 {
            self.correction = None;
        }
        Ok(self)
    }

    /// Predict one tick and return the input datagram to send to the server.
    pub fn submit_input(&mut self, payload: Vec<u8>) -> Result<Packet> {
        let state = self.predicted.as_ref()
            .ok_or_else(|| KeystoneError::state("prediction requires an authoritative snapshot"))?;
        if self.inputs.len() >= self.capacity {
            return Err(KeystoneError::invalid("prediction input horizon is full"));
        }
        validate_payload(&payload)?;
        let tick = state.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("prediction tick exhausted"))?;
        let sequence = self.next_sequence;
        let next_sequence = sequence.checked_add(1)
            .ok_or_else(|| KeystoneError::state("prediction input sequence exhausted"))?;
        let next = self.predictor.predict(state, &payload)?;
        let next = Snapshot::new(next.tick, next.values)?;
        if next.tick != tick {
            return Err(KeystoneError::invalid("predictor returned the wrong tick"));
        }
        if next.values.len() != state.values.len() {
            return Err(KeystoneError::invalid("predictor changed the state shape"));
        }
        let packet = Packet::Input {
            client_id: self.client_id,
            tick,
            sequence,
            payload: payload.clone(),
        };
        self.inputs.insert(tick, InputRecord { sequence, payload });
        self.predicted = Some(next);
        self.next_sequence = next_sequence;
        Ok(packet)
    }

    /// Apply newer authority and replay every still-unconfirmed input in order.
    pub fn reconcile(&mut self, snapshot: Snapshot) -> Result<bool> {
        let snapshot = Snapshot::new(snapshot.tick, snapshot.values)?;
        if let Some(confirmed) = &self.confirmed {
            if snapshot.tick < confirmed.tick {
                return Ok(false);
            }
            if snapshot.tick == confirmed.tick {
                return if snapshot == *confirmed {
                    Ok(false)
                } else {
                    Err(KeystoneError::invalid("conflicting authoritative snapshot"))
                };
            }
            if snapshot.values.len() != confirmed.values.len() {
                return Err(KeystoneError::invalid("authoritative snapshot changed the state shape"));
            }
        }

        let mut replayed = snapshot.clone();
        for (&tick, input) in &self.inputs {
            if tick <= snapshot.tick {
                continue;
            }
            let expected = replayed.tick.checked_add(1)
                .ok_or_else(|| KeystoneError::state("replay tick exhausted"))?;
            if tick != expected {
                return Err(KeystoneError::invalid("prediction replay has an input tick gap"));
            }
            let next = self.predictor.predict(&replayed, &input.payload)?;
            let next = Snapshot::new(next.tick, next.values)?;
            if next.tick != expected {
                return Err(KeystoneError::invalid("predictor returned the wrong replay tick"));
            }
            if next.values.len() != replayed.values.len() {
                return Err(KeystoneError::invalid("predictor changed the replay state shape"));
            }
            replayed = next;
        }

        let correction = if self.smoothing > 0.0 {
            match (&self.predicted, &replayed) {
                (Some(previous), next) if previous.values.len() == next.values.len() => {
                    let error = previous.values.iter().zip(&next.values)
                        .map(|(before, after)| before - after)
                        .collect::<Vec<_>>();
                    let nonzero = error.iter().any(|value| *value != 0.0);
                    nonzero.then_some(error)
                }
                _ => None,
            }
        } else {
            None
        };
        self.inputs.retain(|tick, _| *tick > snapshot.tick);
        self.confirmed = Some(snapshot);
        self.predicted = Some(replayed);
        self.correction = correction;
        Ok(true)
    }

    /// Render state with any remaining authoritative correction applied.
    pub fn render_state(&self) -> Result<Option<Snapshot>> {
        let Some(predicted) = &self.predicted else { return Ok(None); };
        let Some(correction) = &self.correction else { return Ok(Some(predicted.clone())); };
        if correction.len() != predicted.values.len() {
            return Ok(Some(predicted.clone()));
        }
        let values = predicted.values.iter().zip(correction)
            .map(|(value, error)| value + error)
            .collect();
        Ok(Some(Snapshot::new(predicted.tick, values)?))
    }

    /// Multiply the remaining render correction by the configured factor.
    pub fn decay_correction(&mut self) {
        if let Some(correction) = &mut self.correction {
            for value in correction.iter_mut() {
                *value *= self.smoothing;
            }
            if correction.iter().all(|value| value.abs() < 1e-12) {
                self.correction = None;
            }
        }
    }

    pub fn confirmed(&self) -> Option<&Snapshot> {
        self.confirmed.as_ref()
    }

    pub fn predicted(&self) -> Option<&Snapshot> {
        self.predicted.as_ref()
    }

    pub fn pending_len(&self) -> usize {
        self.inputs.len()
    }

    /// Return unconfirmed inputs in tick order for redundant network resend.
    pub fn pending_inputs(&self) -> Vec<Packet> {
        self.inputs.iter().map(|(&tick, input)| Packet::Input {
            client_id: self.client_id,
            tick,
            sequence: input.sequence,
            payload: input.payload.clone(),
        }).collect()
    }
}
