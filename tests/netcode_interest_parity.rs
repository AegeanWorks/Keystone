//! Deterministic replication interest and area-of-interest contracts.

use keystone as k;
use k::netcode::interest::{InterestManager, InterestPolicy};
use k::netcode::replication::{ReplicationServer, Snapshot};
use k::netcode::Packet;

fn world() -> Snapshot {
    // Three entities of four values each; positions occupy the first three.
    Snapshot::new(0, vec![
        0.0, 0.0, 0.0, 1.0,
        10.0, 0.0, 0.0, 2.0,
        20.0, 0.0, 0.0, 3.0,
    ]).unwrap()
}

fn decoded(packet: &Packet) -> Snapshot {
    match packet {
        Packet::Snapshot { tick, payload } => Snapshot::decode(*tick, payload).unwrap(),
        _ => panic!("interest tests expect an uncompressed snapshot packet"),
    }
}

#[test]
fn policy_validates_shape_and_parameters() {
    assert!(InterestPolicy::new(3, 2, 0, 5.0, 1.0).is_err());
    assert!(InterestPolicy::new(3, 4, 2, 5.0, 1.0).is_err());
    assert!(InterestPolicy::new(3, 4, 0, f64::NAN, 1.0).is_err());
    assert!(InterestPolicy::new(3, 4, 0, 5.0, -1.0).is_err());
    assert!(InterestPolicy::new(3, 4, 0, 5.0, 1.0).unwrap().with_always(&[3]).is_err());
    assert!(InterestPolicy::new(3, 4, 0, 5.0, 1.0).unwrap().validate_snapshot(&[0.0; 11]).is_err());
}

#[test]
fn manager_filters_by_viewer_with_stable_entity_order() {
    let mut manager = InterestManager::new(InterestPolicy::new(3, 4, 0, 5.0, 0.0).unwrap());
    manager.register(1, [0.0, 0.0, 0.0]).unwrap();
    manager.register(2, [20.0, 0.0, 0.0]).unwrap();
    let first = manager.filter(1, &world()).unwrap();
    assert_eq!(first.values, vec![0.0, 0.0, 0.0, 1.0]);
    assert_eq!(manager.filter(1, &world()).unwrap(), first);
    assert_eq!(manager.filter(2, &world()).unwrap().values, vec![20.0, 0.0, 0.0, 3.0]);
    assert_eq!(manager.filter(1, &world()).unwrap().tick, 0);
    assert!(manager.filter(3, &world()).is_err());
}

#[test]
fn hysteresis_keeps_entities_inside_the_extended_radius() {
    let mut manager = InterestManager::new(InterestPolicy::new(3, 4, 0, 5.0, 5.0).unwrap());
    manager.register(1, [0.0; 3]).unwrap();
    assert!(manager.relevant(1).unwrap().is_empty());
    manager.set_viewer(1, [5.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    assert!(manager.relevant(1).unwrap().contains(&1));
    manager.set_viewer(1, [0.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    assert!(manager.relevant(1).unwrap().contains(&1));
    manager.set_viewer(1, [-10.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    assert!(!manager.relevant(1).unwrap().contains(&1));
}

#[test]
fn replication_server_delivers_independent_interest_views() {
    let policy = InterestPolicy::new(3, 4, 0, 5.0, 0.0).unwrap();
    let mut server = ReplicationServer::new(8).unwrap().with_interest(policy);
    assert!(server.register_client(1).unwrap().is_none());
    assert!(server.register_client(2).unwrap().is_none());
    server.set_interest_viewer(1, [0.0, 0.0, 0.0]).unwrap();
    server.set_interest_viewer(2, [20.0, 0.0, 0.0]).unwrap();
    let deliveries = server.publish(world()).unwrap();
    assert_eq!(deliveries.len(), 2);
    assert_eq!(decoded(&deliveries[0].1).values, vec![0.0, 0.0, 0.0, 1.0]);
    assert_eq!(decoded(&deliveries[1].1).values, vec![20.0, 0.0, 0.0, 3.0]);
    let retransmitted = server.retransmit(1).unwrap().unwrap();
    assert_eq!(decoded(&retransmitted.1).values, vec![0.0, 0.0, 0.0, 1.0]);
    assert!(server.remove_client(1));
    assert!(server.set_interest_viewer(1, [0.0, 0.0, 0.0]).is_err());
}

#[test]
fn default_replication_remains_unfiltered() {
    let mut server = ReplicationServer::new(8).unwrap();
    server.register_client(1).unwrap();
    server.register_client(2).unwrap();
    let deliveries = server.publish(world()).unwrap();
    assert_eq!(decoded(&deliveries[0].1).values, world().values);
    assert_eq!(decoded(&deliveries[1].1).values, world().values);
}
