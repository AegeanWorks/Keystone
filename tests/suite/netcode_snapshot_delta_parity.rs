//! Deterministic snapshot delta compression and reconstruction contracts.

use keystone::netcode::delta::{SnapshotCompressor, SnapshotDelta}; // aikit:allow-secret -- Rust import path, not a credential.
use keystone::netcode::replication::{Snapshot, SnapshotClient};
use keystone::netcode::{Packet, UdpTransport};
use std::time::{Duration, Instant};

fn snapshot(tick: u32, values: Vec<f64>) -> Snapshot {
    Snapshot::new(tick, values).unwrap()
}

fn delta_packet(packet: &Packet) -> &[u8] {
    match packet {
        Packet::SnapshotDelta { payload, .. } => payload,
        other => panic!("expected SnapshotDelta, got {other:?}"),
    }
}

#[test]
fn sparse_delta_reconstructs_exact_state_on_the_client() {
    let mut compressor = SnapshotCompressor::new();
    let mut client = SnapshotClient::new(4).unwrap();
    let first = snapshot(0, (0..32).map(|value| value as f64).collect());
    assert!(matches!(compressor.compress(first.clone()).unwrap(), Packet::Snapshot { .. }));
    assert!(client.receive(&first.clone().into_packet().unwrap()).unwrap());

    let mut values = first.values.clone();
    values[3] = 99.5;
    values[17] = -4.25;
    let second = snapshot(1, values);
    let packet = compressor.compress(second.clone()).unwrap();
    assert!(matches!(packet, Packet::SnapshotDelta { .. }));
    assert!(delta_packet(&packet).len() < second.encode().unwrap().len());
    assert!(client.receive(&packet).unwrap());
    assert_eq!(client.get(1), Some(&second));
}

#[test]
fn unchanged_state_uses_a_zero_change_delta() {
    let mut compressor = SnapshotCompressor::new();
    compressor.compress(snapshot(0, vec![1.0, 2.0, 3.0])).unwrap();
    let packet = compressor.compress(snapshot(1, vec![1.0, 2.0, 3.0])).unwrap();
    let delta = SnapshotDelta::decode(delta_packet(&packet)).unwrap();
    assert!(delta.changes.is_empty());
}

#[test]
fn compressor_falls_back_to_full_snapshots_when_delta_is_not_smaller() {
    let mut compressor = SnapshotCompressor::new();
    compressor.compress(snapshot(0, vec![0.0; 128])).unwrap();
    let packet = compressor.compress(snapshot(1, (0..128).map(|value| value as f64).collect())).unwrap();
    assert!(matches!(packet, Packet::Snapshot { .. }));
}

#[test]
fn shape_changes_and_out_of_order_ticks_are_handled_explicitly() {
    let mut compressor = SnapshotCompressor::new();
    compressor.compress(snapshot(0, vec![0.0, 0.0])).unwrap();
    assert!(matches!(
        compressor.compress(snapshot(1, vec![1.0])).unwrap(),
        Packet::Snapshot { .. }
    ));
    assert!(compressor.compress(snapshot(0, vec![1.0])).is_err());
}

#[test]
fn delta_packet_round_trips_through_the_binary_protocol() {
    let packet = Packet::SnapshotDelta {
        tick: 9,
        payload: SnapshotDelta::new(8, 2, vec![(1, 4.5)]).unwrap().encode().unwrap(),
    };
    assert_eq!(Packet::decode(&packet.encode().unwrap()).unwrap(), packet);
}

#[test]
fn malformed_deltas_are_rejected() {
    let valid = SnapshotDelta::new(0, 2, vec![(1, 4.5)]).unwrap().encode().unwrap();
    assert!(SnapshotDelta::decode(&valid[..valid.len() - 1]).is_err());
    let mut bad_magic = valid.clone();
    bad_magic[0] = b'X';
    assert!(SnapshotDelta::decode(&bad_magic).is_err());
    assert!(SnapshotDelta::new(0, 2, vec![(2, 1.0)]).is_err());
    assert!(SnapshotDelta::new(0, 2, vec![(1, 1.0), (1, 2.0)]).is_err());
    assert!(SnapshotDelta::new(0, 2, vec![(1, 2.0), (0, 1.0)]).is_err());
    assert!(SnapshotDelta::new(0, 2, vec![(0, f64::NAN)]).is_err());
}

#[test]
fn applying_delta_validates_base_tick_shape_and_forward_progress() {
    let delta = SnapshotDelta::new(0, 2, vec![(1, 4.5)]).unwrap();
    assert_eq!(delta.apply(&snapshot(0, vec![1.0, 2.0]), 1).unwrap(), snapshot(1, vec![1.0, 4.5]));
    assert!(delta.apply(&snapshot(1, vec![1.0, 2.0]), 1).is_err());
    assert!(delta.apply(&snapshot(0, vec![1.0]), 1).is_err());
    assert!(delta.apply(&snapshot(0, vec![1.0, 2.0]), 0).is_err());
}

#[test]
fn client_rejects_delta_without_its_base_snapshot() {
    let packet = Packet::SnapshotDelta {
        tick: 1,
        payload: SnapshotDelta::new(0, 1, vec![(0, 2.0)]).unwrap().encode().unwrap(),
    };
    let mut client = SnapshotClient::new(2).unwrap();
    assert!(client.receive(&packet).is_err());
}

fn recv_deadline(
    transport: &UdpTransport,
    deadline: Instant,
) -> keystone::Result<Packet> {
    loop {
        if let Some((_, packet)) = transport.recv_from()? { return Ok(packet); }
        if Instant::now() >= deadline {
            return Err(keystone::KeystoneError::state("UDP delta receive timed out"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn delta_snapshot_reconstructs_over_udp_loopback() {
    let server = UdpTransport::bind("127.0.0.1:0").unwrap();
    let client_socket = UdpTransport::bind("127.0.0.1:0").unwrap();
    let mut compressor = SnapshotCompressor::new();
    let mut client = SnapshotClient::new(3).unwrap();
    let first = snapshot(0, vec![0.0, 0.0, 0.0]);
    client.receive(&first.clone().into_packet().unwrap()).unwrap();
    compressor.compress(first).unwrap();
    let packet = compressor.compress(snapshot(1, vec![0.0, 5.0, 0.0])).unwrap();
    server.send_to(client_socket.local_addr().unwrap(), &packet).unwrap();
    let received = recv_deadline(&client_socket, Instant::now() + Duration::from_secs(2)).unwrap();
    assert!(client.receive(&received).unwrap());
    assert_eq!(client.get(1), Some(&snapshot(1, vec![0.0, 5.0, 0.0])));
}
