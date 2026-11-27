//! Reconnect snapshot resynchronization and continuity contracts.

use keystone::netcode::replication::{ReplicationServer, Snapshot, SnapshotClient};
use keystone::netcode::session::SessionRegistry;
use keystone::netcode::Packet;

fn snapshot(tick: u32) -> Snapshot {
    Snapshot::new(tick, vec![tick as f64, tick as f64 + 0.5]).unwrap()
}

fn packet_tick(packet: &Packet) -> u32 {
    match packet {
        Packet::Snapshot { tick, .. } => *tick,
        other => panic!("expected snapshot, got {other:?}"),
    }
}

#[test]
fn server_resync_returns_ordered_packets_and_tracks_delivery() {
    let mut server = ReplicationServer::new(4).unwrap();
    server.register_client(7).unwrap();
    for tick in 0..4 {
        server.publish(snapshot(tick)).unwrap();
    }
    assert!(server.acknowledge(7, 0).unwrap());
    let packets = server.resync_snapshots(7, 1, 3).unwrap();
    assert_eq!(packets.iter().map(packet_tick).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(server.retransmit(7).unwrap().unwrap().0, 1);
    assert!(server.acknowledge(7, 1).unwrap());
    assert!(server.acknowledge(7, 2).unwrap());
    assert!(server.acknowledge(7, 3).unwrap());
    assert!(server.retransmit(7).unwrap().is_none());
}

#[test]
fn resync_rejects_missing_retained_ticks_without_partial_delivery() {
    let mut server = ReplicationServer::new(3).unwrap();
    server.register_client(7).unwrap();
    server.publish(snapshot(0)).unwrap();
    server.publish(snapshot(2)).unwrap();
    assert!(server.resync_snapshots(7, 0, 2).is_err());
    assert_eq!(server.retransmit(7).unwrap().unwrap().0, 0);
}

#[test]
fn resync_rejects_ranges_wider_than_history_and_unknown_clients() {
    let mut server = ReplicationServer::new(2).unwrap();
    server.register_client(7).unwrap();
    for tick in 0..3 {
        server.publish(snapshot(tick)).unwrap();
    }
    assert!(server.resync_snapshots(7, 0, 2).is_err());
    assert!(server.resync_snapshots(99, 0, 1).is_err());
    assert!(server.resync_snapshots(7, 2, 1).unwrap().is_empty());
}

#[test]
fn client_detects_missing_ticks_and_ignores_duplicate_snapshots() {
    let mut client = SnapshotClient::new(3).unwrap();
    assert!(client.receive(&snapshot(2).into_packet().unwrap()).unwrap());
    assert!(client.receive(&snapshot(0).into_packet().unwrap()).unwrap());
    assert!(!client.receive(&snapshot(2).into_packet().unwrap()).unwrap());
    assert_eq!(client.missing_ticks(0, 2).unwrap(), vec![1]);
    assert!(client.receive(&snapshot(1).into_packet().unwrap()).unwrap());
    assert!(client.missing_ticks(0, 2).unwrap().is_empty());
    assert!(client.missing_ticks(0, 3).is_err());
}

#[test]
fn reconnect_ticket_drives_complete_snapshot_range_rebuild() {
    let mut sessions = SessionRegistry::new(42, 10).unwrap();
    let ticket = sessions.connect(99, 0).unwrap();
    sessions.heartbeat(ticket.client_id, 3, 3).unwrap();
    let resumed = sessions.resume(ticket.token, 1, 4).unwrap().unwrap();
    assert_eq!(resumed.start_tick, 2);
    assert_eq!(resumed.server_tick, 3);

    let mut server = ReplicationServer::new(4).unwrap();
    for tick in 0..=3 {
        server.publish(snapshot(tick)).unwrap();
    }
    server.register_client(ticket.client_id).unwrap();
    let packets = server.resync_snapshots(
        ticket.client_id,
        resumed.start_tick,
        resumed.server_tick,
    ).unwrap();
    let mut client = SnapshotClient::new(4).unwrap();
    for packet in packets {
        assert!(client.receive(&packet).unwrap());
    }
    assert!(client.missing_ticks(resumed.start_tick, resumed.server_tick).unwrap().is_empty());
    assert_eq!(client.get(3).unwrap(), &snapshot(3));
}
