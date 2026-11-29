//! Deterministic authoritative networking runtime contracts.

use keystone as k;
use k::net_runtime::{NetRuntime, NetSimulation};
use k::netcode::replication::Snapshot;
use serde_json::json;

fn input(deltas: &[f64]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(deltas.len() * 8);
    for delta in deltas { bytes.extend_from_slice(&delta.to_le_bytes()); }
    bytes
}

#[test]
fn authoritative_steps_are_deterministic() {
    let mut first = NetSimulation::new(vec![0.0, 10.0]).unwrap();
    let mut replay = NetSimulation::new(vec![0.0, 10.0]).unwrap();
    let step = input(&[1.5, -2.0]);
    let one = first.step(&step).unwrap();
    let two = replay.step(&step).unwrap();
    assert_eq!(one, two);
    assert_eq!(one.tick, 1);
    assert_eq!(one.values, vec![1.5, 8.0]);
    assert_eq!(first.report(), replay.report());
    assert!(first.step(&[1u8; 9]).is_err());
}

#[test]
fn prediction_reconciles_without_divergence() {
    let mut runtime = NetRuntime::new(vec![0.0, 0.0], 7).unwrap();
    assert_eq!(runtime.report()["divergence"], 0);
    for delta in [1.0, 2.0, -3.0] {
        runtime.step(input(&[delta, 0.0])).unwrap();
    }
    let report = runtime.report();
    assert_eq!(report["tick"], 3);
    assert_eq!(report["divergence"], 0);
    assert_eq!(report["confirmed_tick"], 3);
    assert_eq!(report["state"], report["predicted"]);
    assert!(report["reconciliations"].as_u64().unwrap() >= 3);
}

#[test]
fn serialized_runtime_replays_identically() {
    let mut runtime = NetRuntime::new(vec![4.0, 5.0], 9).unwrap();
    for delta in [0.5, -1.5, 2.0] { runtime.step(input(&[delta, 0.25])).unwrap(); }
    let encoded = runtime.to_json();
    let restored = NetRuntime::from_json(&encoded).unwrap();
    assert_eq!(restored.report(), runtime.report());
    let mut replay = NetRuntime::from_json(&encoded).unwrap();
    let next = replay.step(input(&[3.0, 0.0])).unwrap();
    let mut direct = NetRuntime::from_json(&encoded).unwrap();
    assert_eq!(next, direct.step(input(&[3.0, 0.0])).unwrap());
}

#[test]
fn replay_of_same_inputs_matches_snapshot_for_snapshot() {
    let mut a = NetRuntime::new(vec![0.0], 1).unwrap();
    let mut b = NetRuntime::new(vec![0.0], 1).unwrap();
    let inputs: Vec<Vec<u8>> = vec![input(&[1.0]), input(&[2.0]), input(&[-1.0])];
    let mut snapshots = Vec::new();
    for datagram in &inputs {
        let first = a.step(datagram.clone()).unwrap();
        let second = b.step(datagram.clone()).unwrap();
        assert_eq!(first, second);
        snapshots.push(Snapshot::new(first["tick"].as_u64().unwrap() as u32, vec![
            first["state"][0].as_f64().unwrap(),
        ]).unwrap());
    }
    assert_eq!(snapshots[2].values, vec![2.0]);
    assert_eq!(a.report(), b.report());
}

#[test]
fn invalid_runtime_inputs_are_rejected() {
    assert!(NetRuntime::new(Vec::new(), 1).is_err());
    let mut runtime = NetRuntime::new(vec![0.0], 1).unwrap();
    assert!(runtime.step(vec![1u8; 9]).is_err());
    assert!(NetRuntime::from_json(&json!(null)).is_err());
}
