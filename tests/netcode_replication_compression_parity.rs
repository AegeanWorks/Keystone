//! Authoritative per-client snapshot compression contracts.

use keystone::netcode::replication::{ReplicationServer, Snapshot, SnapshotClient};
use keystone::netcode::Packet;

fn snapshot(tick: u32, values: Vec<f64>) -> Snapshot {
    Snapshot::new(tick, values).unwrap()
}

fn is_delta(packet: &Packet) -> bool {
    matches!(packet, Packet::SnapshotDelta { .. })
}

#[test]
fn default_replication_delivery_remains_full_snapshot() {
    let mut server = ReplicationServer::new(3).unwrap();
    server.register_client(1).unwrap();
    let first = server.publish(snapshot(0, vec![0.0, 0.0, 0.0])).unwrap();
    let second = server.publish(snapshot(1, vec![0.0, 5.0, 0.0])).unwrap();
    assert!(!is_delta(&first[0].1));
    assert!(!is_delta(&second[0].1));
}

#[test]
fn compression_emits_sparse_delta_after_the_initial_full_snapshot() {
    let mut server = ReplicationServer::new(3).unwrap().with_compression();
    server.register_client(1).unwrap();
    let first = server.publish(snapshot(0, vec![0.0, 0.0, 0.0])).unwrap();
    let second = server.publish(snapshot(1, vec![0.0, 5.0, 0.0])).unwrap();
    assert!(!is_delta(&first[0].1));
    assert!(is_delta(&second[0].1));
}

#[test]
fn late_registration_establishes_its_own_compression_baseline() {
    let mut server = ReplicationServer::new(3).unwrap().with_compression();
    server.register_client(1).unwrap();
    server.publish(snapshot(0, vec![0.0, 0.0, 0.0])).unwrap();
    let initial = server.register_client(2).unwrap().unwrap();
    assert!(!is_delta(&initial));
    let deliveries = server.publish(snapshot(1, vec![0.0, 5.0, 0.0])).unwrap();
    assert_eq!(deliveries.len(), 2);
    assert!(deliveries.iter().all(|(_, packet)| is_delta(packet)));
}

#[test]
fn resync_sends_full_packets_and_reestablishes_the_delta_baseline() {
    let mut server = ReplicationServer::new(4).unwrap().with_compression();
    let mut client = SnapshotClient::new(4).unwrap();
    server.register_client(1).unwrap();
    for packet in server.publish(snapshot(0, vec![0.0, 0.0, 0.0])).unwrap() {
        client.receive(&packet.1).unwrap();
    }
    for packet in server.publish(snapshot(1, vec![0.0, 5.0, 0.0])).unwrap() {
        client.receive(&packet.1).unwrap();
    }
    let resync = server.resync_snapshots(1, 0, 1).unwrap();
    assert!(resync.iter().all(|packet| !is_delta(packet)));
    for packet in resync {
        assert!(!client.receive(&packet).unwrap());
    }
    let next = server.publish(snapshot(2, vec![0.0, 5.0, 9.0])).unwrap();
    assert!(is_delta(&next[0].1));
    assert!(client.receive(&next[0].1).unwrap());
    assert_eq!(client.get(2), Some(&snapshot(2, vec![0.0, 5.0, 9.0])));
}

#[test]
fn per_client_compressors_do_not_share_baselines() {
    let mut server = ReplicationServer::new(4).unwrap().with_compression();
    server.register_client(1).unwrap();
    server.register_client(2).unwrap();
    server.publish(snapshot(0, vec![0.0; 32])).unwrap();
    server.remove_client(2);
    let mut second_values = vec![0.0; 32];
    second_values[0] = 1.0;
    server.publish(snapshot(1, second_values.clone())).unwrap();
    server.register_client(2).unwrap();
    let mut third_values = second_values;
    third_values[1] = 2.0;
    let deliveries = server.publish(snapshot(2, third_values)).unwrap();
    assert_eq!(deliveries.len(), 2);
    assert!(deliveries.iter().all(|(_, packet)| is_delta(packet)));
}
