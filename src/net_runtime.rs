//! Authoritative fixed-step networking runtime with prediction replay.

use crate::error::{KeystoneError, Result};
use crate::netcode::prediction::{PredictionClient, Predictor};
use crate::netcode::replication::Snapshot;
use crate::netcode::Packet;
use serde_json::{json, Value};

const INPUT_HORIZON: usize = 32;

fn apply_input(state: &[f64], input: &[u8]) -> Result<Vec<f64>> {
    if input.len() % 8 != 0 || input.len() > crate::netcode::MAX_PAYLOAD_BYTES {
        return Err(KeystoneError::invalid("network input must be whole f64 datagrams"));
    }
    Ok(state.iter().enumerate().map(|(index, value)| {
        let start = index * 8;
        if start + 8 <= input.len() {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&input[start..start + 8]);
            value + f64::from_le_bytes(bytes)
        } else {
            *value
        }
    }).collect())
}

/// Pure fixed-step transition shared by authority and client prediction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepPredictor;

impl Predictor for StepPredictor {
    fn predict(&self, state: &Snapshot, input: &[u8]) -> Result<Snapshot> {
        Snapshot::new(state.tick + 1, apply_input(&state.values, input)?)
    }
}

/// Authoritative simulation advanced once per fixed tick.
#[derive(Debug, Clone, PartialEq)]
pub struct NetSimulation {
    pub tick: u32,
    pub state: Vec<f64>,
}

impl NetSimulation {
    pub fn new(state: Vec<f64>) -> Result<Self> {
        if state.is_empty() || state.iter().any(|value| !value.is_finite()) {
            return Err(KeystoneError::invalid("network state must be finite and non-empty"));
        }
        Ok(Self { tick: 0, state })
    }

    pub fn step(&mut self, input: &[u8]) -> Result<Snapshot> {
        self.state = apply_input(&self.state, input)?;
        self.tick += 1;
        self.snapshot()
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        Snapshot::new(self.tick, self.state.clone())
    }

    pub fn to_json(&self) -> Value {
        json!({"tick": self.tick, "state": self.state})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let state = value.get("state").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("network state must be an array"))?
            .iter().map(|entry| entry.as_f64()
                .ok_or_else(|| KeystoneError::invalid("network state must be numeric")))
            .collect::<Result<Vec<_>>>()?;
        let mut simulation = Self::new(state)?;
        simulation.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("network tick is required"))? as u32;
        Ok(simulation)
    }

    pub fn report(&self) -> Value {
        json!({"tick": self.tick, "state": self.state})
    }
}

/// Authoritative server paired with a predicting client and replay counters.
pub struct NetRuntime {
    server: NetSimulation,
    client: PredictionClient,
    client_id: u64,
    reconciliations: u64,
    divergence: u64,
}

impl NetRuntime {
    pub fn new(state: Vec<f64>, client_id: u64) -> Result<Self> {
        let server = NetSimulation::new(state)?;
        let mut client = PredictionClient::new(client_id, INPUT_HORIZON, StepPredictor)?;
        client.reconcile(server.snapshot()?)?;
        Ok(Self { server, client, client_id, reconciliations: 0, divergence: 0 })
    }

    /// Predict one tick, advance authority, reconcile and count divergence.
    pub fn step(&mut self, input: Vec<u8>) -> Result<Value> {
        let _packet = self.client.submit_input(input.clone())?;
        let authority = self.server.step(&input)?;
        if self.client.reconcile(authority.clone())? { self.reconciliations += 1; }
        if let Some(predicted) = self.client.predicted() {
            if predicted.values != authority.values { self.divergence += 1; }
        }
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        let confirmed = self.client.confirmed();
        json!({
            "schema": 1, "tick": self.server.tick, "state": self.server.state,
            "client_id": self.client_id,
            "predicted": self.client.predicted().map(|snapshot| &snapshot.values),
            "confirmed_tick": confirmed.map(|snapshot| snapshot.tick),
            "pending": self.client.pending_len(),
            "reconciliations": self.reconciliations, "divergence": self.divergence,
        })
    }

    fn snapshot_json(snapshot: &Snapshot) -> Value {
        json!({"tick": snapshot.tick, "values": snapshot.values})
    }

    pub fn to_json(&self) -> Value {
        let pending = self.client.pending_inputs().iter()
            .filter_map(|packet| packet.encode().ok()).collect::<Vec<_>>();
        json!({
            "schema": 1, "client_id": self.client_id, "server": self.server.to_json(),
            "confirmed": self.client.confirmed().map(Self::snapshot_json),
            "predicted": self.client.predicted().map(Self::snapshot_json),
            "pending": pending,
            "reconciliations": self.reconciliations, "divergence": self.divergence,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let client_id = value.get("client_id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("network client id is required"))?;
        let server = NetSimulation::from_json(
            value.get("server").ok_or_else(|| KeystoneError::invalid("network server is required"))?)?;
        let mut client = PredictionClient::new(client_id, INPUT_HORIZON, StepPredictor)?;
        if let Some(confirmed) = value.get("confirmed").filter(|entry| !entry.is_null()) {
            client.reconcile(Self::decode_snapshot(confirmed)?)?;
        }
        if let Some(pending) = value.get("pending").and_then(Value::as_array) {
            for entry in pending {
                let bytes = entry.as_array()
                    .ok_or_else(|| KeystoneError::invalid("pending packet must be bytes"))?
                    .iter().map(|value| value.as_u64().map(|number| number as u8)
                        .ok_or_else(|| KeystoneError::invalid("pending packet byte is invalid")))
                    .collect::<Result<Vec<u8>>>()?;
                if let Packet::Input { payload, .. } = Packet::decode(&bytes)? {
                    client.submit_input(payload)?;
                }
            }
        }
        let reconciliations = value.get("reconciliations").and_then(Value::as_u64).unwrap_or(0);
        let divergence = value.get("divergence").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { server, client, client_id, reconciliations, divergence })
    }

    fn decode_snapshot(value: &Value) -> Result<Snapshot> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("snapshot tick is required"))? as u32;
        let values = value.get("values").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("snapshot values are required"))?
            .iter().map(|entry| entry.as_f64()
                .ok_or_else(|| KeystoneError::invalid("snapshot value must be numeric")))
            .collect::<Result<Vec<_>>>()?;
        Snapshot::new(tick, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_decoding_is_bounded() {
        assert!(apply_input(&[1.0], &[0u8; 9]).is_err());
        assert_eq!(apply_input(&[1.0], &[]).unwrap(), vec![1.0]);
        assert_eq!(apply_input(&[1.0], &2.0f64.to_le_bytes()).unwrap(), vec![3.0]);
    }

    #[test]
    fn predictor_advances_one_tick() {
        let snapshot = Snapshot::new(3, vec![1.0]).unwrap();
        let predicted = StepPredictor.predict(&snapshot, &1.0f64.to_le_bytes()).unwrap();
        assert_eq!(predicted.tick, 4);
        assert_eq!(predicted.values, vec![2.0]);
    }
}
