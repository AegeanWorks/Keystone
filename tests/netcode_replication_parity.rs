//! Deterministic snapshot replication, interpolation and delivery contracts.

use keystone::netcode::replication::{
    ReplicationServer, Snapshot, SnapshotClient, SnapshotHistory, MAX_SNAPSHOT_VALUES,
};
use keystone::netcode::{Packet, UdpTransport, MAX_CLIENTS};
use keystone::KeystoneError;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

#[test]
fn snapshot_payload_round_trips_and_rejects_invalid_state() {
    let values: Vec<f64> = (0..MAX_SNAPSHOT_VALUES).map(|value| value as f64).collect();
    let snapshot = Snapshot::new(7, values.clone()).unwrap();
    let payload = snapshot.encode().unwrap();
    assert_eq!(payload.len(), MAX_SNAPSHOT_VALUES * 8);
    assert_eq!(Snapshot::decode(7, &payload).unwrap(), snapshot);
    assert_eq!(snapshot.clone().into_packet().unwrap(), Packet::Snapshot {
        tick: 7,
        payload,
    });

    assert!(Snapshot::new(0, vec![f64::NAN]).is_err());
    assert!(Snapshot::new(0, vec![f64::INFINITY]).is_err());
    assert!(Snapshot::new(0, vec![0.0; MAX_SNAPSHOT_VALUES + 1]).is_err());
    assert!(Snapshot::decode(0, &[0u8; 7]).is_err());
    assert!(Snapshot::decode(0, &f64::NAN.to_le_bytes()).is_err());
    assert!(Snapshot::decode(0, &vec![0u8; (MAX_SNAPSHOT_VALUES + 1) * 8]).is_err());
}

#[test]
fn history_accepts_out_of_order_samples_and_interpolates_deterministically() {
    let mut history = SnapshotHistory::new(3).unwrap();
    assert!(history.insert(Snapshot::new(2, vec![20.0, 4.0]).unwrap()).unwrap());
    assert!(history.insert(Snapshot::new(0, vec![0.0, 0.0]).unwrap()).unwrap());
    assert!(history.insert(Snapshot::new(1, vec![10.0, 2.0]).unwrap()).unwrap());
    assert_eq!(history.interpolate(1, 0.25).unwrap().unwrap(), Snapshot {
        tick: 1,
        values: vec![12.5, 2.5],
    });
    assert_eq!(history.interpolate(1, 0.0).unwrap().unwrap().values, vec![10.0, 2.0]);
    assert_eq!(history.interpolate(1, 1.0).unwrap().unwrap(), Snapshot {
        tick: 2,
        values: vec![20.0, 4.0],
    });
}

#[test]
fn history_is_bounded_and_rejects_stale_or_conflicting_samples() {
    let mut history = SnapshotHistory::new(2).unwrap();
    history.insert(Snapshot::new(5, vec![5.0]).unwrap()).unwrap();
    history.insert(Snapshot::new(6, vec![6.0]).unwrap()).unwrap();
    assert!(history.insert(Snapshot::new(4, vec![4.0]).unwrap()).is_err());
    assert!(!history.insert(Snapshot::new(6, vec![6.0]).unwrap()).unwrap());
    assert!(history.insert(Snapshot::new(6, vec![9.0]).unwrap()).is_err());
    assert!(history.insert(Snapshot::new(7, vec![7.0]).unwrap()).unwrap());
    assert!(history.get(5).is_none());
    assert!(history.get(6).is_some());
    assert!(history.get(7).is_some());
    assert!(SnapshotHistory::new(0).is_err());
}

#[test]
fn history_reports_gaps_shape_mismatches_and_invalid_alpha() {
    let mut history = SnapshotHistory::new(4).unwrap();
    history.insert(Snapshot::new(0, vec![0.0]).unwrap()).unwrap();
    history.insert(Snapshot::new(2, vec![20.0]).unwrap()).unwrap();
    assert!(history.interpolate(0, 0.5).unwrap().is_none());
    assert!(history.interpolate(0, -0.1).is_err());
    assert!(history.interpolate(0, 1.1).is_err());
    assert!(history.interpolate(0, f64::NAN).is_err());

    let mut mismatch = SnapshotHistory::new(2).unwrap();
    mismatch.insert(Snapshot::new(0, vec![0.0]).unwrap()).unwrap();
    mismatch.insert(Snapshot::new(1, vec![1.0, 2.0]).unwrap()).unwrap();
    assert!(mismatch.interpolate(0, 0.5).is_err());
}

#[test]
fn client_decodes_snapshot_packets_and_ignores_duplicates() {
    let packet = Snapshot::new(3, vec![30.0]).unwrap().into_packet().unwrap();
    let mut client = SnapshotClient::new(2).unwrap();
    assert!(client.receive(&packet).unwrap());
    assert!(!client.receive(&packet).unwrap());
    assert_eq!(client.interpolate(3, 0.0).unwrap().unwrap().values, vec![30.0]);
    assert!(client.receive(&Packet::Ping { nonce: 1 }).is_err());
}

#[test]
fn server_publishes_to_registered_clients_and_enforces_tick_order() {
    let mut server = ReplicationServer::new(3).unwrap();
    assert!(server.publish(Snapshot::new(1, vec![1.0]).unwrap()).is_err());
    assert!(server.publish(Snapshot::new(0, vec![0.0]).unwrap()).unwrap().is_empty());
    assert!(server.register_client(1).unwrap().is_some());
    assert!(server.register_client(2).unwrap().is_some());
    assert!(server.register_client(2).is_err());
    let deliveries = server.publish(Snapshot::new(1, vec![10.0]).unwrap()).unwrap();
    assert_eq!(deliveries.iter().map(|(client, _)| *client).collect::<Vec<_>>(), vec![1, 2]);
    for (_, packet) in &deliveries {
        assert_eq!(Snapshot::decode(1, match packet {
            Packet::Snapshot { payload, .. } => payload,
            other => panic!("expected snapshot, got {other:?}"),
        }).unwrap().values, vec![10.0]);
    }
    assert!(server.publish(Snapshot::new(1, vec![10.0]).unwrap()).is_err());
    assert!(server.acknowledge(99, 1).is_err());
    assert!(server.remove_client(2));
    assert!(!server.remove_client(2));
}

#[test]
fn late_registration_receives_the_latest_snapshot() {
    let mut server = ReplicationServer::new(2).unwrap();
    server.publish(Snapshot::new(0, vec![0.0]).unwrap()).unwrap();
    server.publish(Snapshot::new(1, vec![10.0]).unwrap()).unwrap();
    let initial = server.register_client(7).unwrap().unwrap();
    assert_eq!(initial, Packet::Snapshot {
        tick: 1,
        payload: Snapshot::new(1, vec![10.0]).unwrap().encode().unwrap(),
    });
    assert!(server.register_client(7).is_err());
    assert_eq!(server.retransmit(7).unwrap().unwrap().0, 1);
    assert!(server.acknowledge(7, 1).unwrap());
    assert_eq!(server.acknowledged_through(7).unwrap(), Some(1));
    assert!(server.retransmit(7).unwrap().is_none());
}

#[test]
fn acknowledgements_are_per_client_and_out_of_order_safe() {
    let mut server = ReplicationServer::new(4).unwrap();
    server.register_client(1).unwrap();
    server.register_client(2).unwrap();
    server.publish(Snapshot::new(0, vec![0.0]).unwrap()).unwrap();
    assert!(server.acknowledge(1, 0).unwrap());
    assert!(!server.acknowledge(1, 0).unwrap());
    assert_eq!(server.acknowledged_through(1).unwrap(), Some(0));
    assert_eq!(server.acknowledged_through(2).unwrap(), None);
    assert!(server.retransmit(1).unwrap().is_none());
    assert_eq!(server.retransmit(2).unwrap().unwrap().0, 0);
}

#[test]
fn retransmission_selects_oldest_unacked_and_advances_contiguous_frontier() {
    let mut server = ReplicationServer::new(4).unwrap();
    server.register_client(9).unwrap();
    for tick in 0..3 {
        server.publish(Snapshot::new(tick, vec![tick as f64]).unwrap()).unwrap();
    }
    assert!(server.acknowledge(9, 1).unwrap());
    assert_eq!(server.acknowledged_through(9).unwrap(), None);
    assert_eq!(server.retransmit(9).unwrap().unwrap().0, 0);
    assert!(server.acknowledge(9, 0).unwrap());
    assert_eq!(server.acknowledged_through(9).unwrap(), Some(1));
    assert_eq!(server.retransmit(9).unwrap().unwrap().0, 2);
    assert!(server.acknowledge(9, 2).unwrap());
    assert_eq!(server.acknowledged_through(9).unwrap(), Some(2));
    assert!(server.retransmit(9).unwrap().is_none());
}

#[test]
fn history_eviction_expires_unacknowledged_deliveries() {
    let mut server = ReplicationServer::new(2).unwrap();
    server.register_client(1).unwrap();
    for tick in 0..3 {
        server.publish(Snapshot::new(tick, vec![tick as f64]).unwrap()).unwrap();
    }
    assert!(!server.acknowledge(1, 0).unwrap());
    assert_eq!(server.retransmit(1).unwrap().unwrap().0, 1);
    assert!(server.acknowledge(1, 1).unwrap());
    assert_eq!(server.retransmit(1).unwrap().unwrap().0, 2);
}

#[test]
fn server_enforces_its_client_limit() {
    let mut server = ReplicationServer::new(2).unwrap();
    for client in 0..MAX_CLIENTS as u64 {
        assert!(server.register_client(client).unwrap().is_none());
    }
    let error = server.register_client(MAX_CLIENTS as u64).unwrap_err();
    assert!(matches!(error, KeystoneError { .. }));
}

fn recv_deadline(
    transport: &UdpTransport,
    deadline: Instant,
) -> keystone::Result<(SocketAddr, Packet)> {
    loop {
        if let Some(packet) = transport.recv_from()? { return Ok(packet); }
        if Instant::now() >= deadline {
            return Err(KeystoneError::state("UDP replication receive timed out"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn replication_exchanges_snapshots_and_acknowledgements_over_udp() {
    let server_socket = UdpTransport::bind("127.0.0.1:0").unwrap();
    let client_socket = UdpTransport::bind("127.0.0.1:0").unwrap();
    let mut server = ReplicationServer::new(2).unwrap();
    let mut client = SnapshotClient::new(2).unwrap();
    server.register_client(7).unwrap();
    let deliveries = server.publish(Snapshot::new(0, vec![0.0, 10.0]).unwrap()).unwrap();
    server_socket.send_to(client_socket.local_addr().unwrap(), &deliveries[0].1).unwrap();
    let (_, packet) = recv_deadline(
        &client_socket,
        Instant::now() + Duration::from_secs(2),
    ).unwrap();
    assert!(client.receive(&packet).unwrap());

    client_socket.send_to(server_socket.local_addr().unwrap(), &Packet::Ack {
        client_id: 7,
        tick: 0,
        sequence: 0,
    }).unwrap();
    let (_, packet) = recv_deadline(
        &server_socket,
        Instant::now() + Duration::from_secs(2),
    ).unwrap();
    match packet {
        Packet::Ack { client_id, tick, .. } => {
            assert!(server.acknowledge(client_id, tick).unwrap());
        }
        other => panic!("expected acknowledgement, got {other:?}"),
    }
    assert_eq!(server.acknowledged_through(7).unwrap(), Some(0));
    assert_eq!(client.interpolate(0, 0.0).unwrap().unwrap().values, vec![0.0, 10.0]);
}
