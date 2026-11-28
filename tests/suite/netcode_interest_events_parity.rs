//! Deterministic interest enter/leave event contracts.

use keystone as k;
use k::netcode::interest::{InterestChange, InterestManager, InterestPolicy};
use k::netcode::replication::Snapshot;

fn world() -> Snapshot {
    Snapshot::new(0, vec![
        0.0, 0.0, 0.0, 1.0,
        10.0, 0.0, 0.0, 2.0,
        20.0, 0.0, 0.0, 3.0,
    ]).unwrap()
}

#[test]
fn initial_filter_reports_all_visible_entities_as_entered() {
    let mut manager = InterestManager::new(InterestPolicy::new(3, 4, 0, 5.0, 0.0).unwrap());
    manager.register(1, [0.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    let change = manager.drain_changes(1).unwrap();
    assert_eq!(change.entered, vec![0]);
    assert!(change.left.is_empty());
    assert_eq!(manager.drain_changes(1).unwrap(), InterestChange::default());
}

#[test]
fn moving_viewer_reports_sorted_leave_and_enter_events() {
    let mut manager = InterestManager::new(InterestPolicy::new(3, 4, 0, 12.0, 0.0).unwrap());
    manager.register(1, [0.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    assert_eq!(manager.drain_changes(1).unwrap().entered, vec![0, 1]);
    manager.set_viewer(1, [20.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    let change = manager.drain_changes(1).unwrap();
    assert_eq!(change.left, vec![0]);
    assert_eq!(change.entered, vec![2]);
    manager.set_viewer(1, [0.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    let change = manager.drain_changes(1).unwrap();
    assert_eq!(change.left, vec![2]);
    assert_eq!(change.entered, vec![0]);
}

#[test]
fn hysteresis_suppresses_leave_events_inside_the_extended_radius() {
    let mut manager = InterestManager::new(InterestPolicy::new(3, 4, 0, 5.0, 5.0).unwrap());
    manager.register(1, [10.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    assert_eq!(manager.drain_changes(1).unwrap().entered, vec![1]);
    manager.set_viewer(1, [0.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    let retained = manager.drain_changes(1).unwrap();
    assert_eq!(retained.entered, vec![0]);
    assert!(retained.left.is_empty(), "entity 1 stays relevant inside the extended radius");
    manager.set_viewer(1, [-10.0, 0.0, 0.0]).unwrap();
    manager.filter(1, &world()).unwrap();
    let departed = manager.drain_changes(1).unwrap();
    assert_eq!(departed.left, vec![1]);
    assert!(departed.entered.is_empty());
}

#[test]
fn changes_are_per_client_and_validate_client_ids() {
    let policy = InterestPolicy::new(3, 4, 0, 12.0, 0.0).unwrap().with_always(&[2]).unwrap();
    let mut manager = InterestManager::new(policy);
    manager.register(1, [0.0, 0.0, 0.0]).unwrap();
    manager.register(2, [20.0, 0.0, 0.0]).unwrap();
    assert!(manager.drain_changes(9).is_err());
    manager.filter(1, &world()).unwrap();
    manager.filter(2, &world()).unwrap();
    assert_eq!(manager.drain_changes(1).unwrap().entered, vec![0, 1, 2]);
    assert_eq!(manager.drain_changes(2).unwrap().entered, vec![1, 2]);
    assert!(manager.remove(1));
    assert!(manager.drain_changes(1).is_err());
}
