//! Real-time priority streaming and eviction-feedback contracts.

use keystone as k;
use k::asset_server::LoadState;
use k::lod::{LodGroup, LodLevel};
use k::priority_stream::{PriorityStream, StreamPolicy, StreamRequest, StreamingServer};
use std::collections::BTreeMap;

fn request(id: &str, priority: f64, bytes: u64) -> StreamRequest {
    StreamRequest::new(id, id, "lod0", priority, 1.0, bytes).unwrap()
}

fn policy(resident: usize, bytes: u64) -> StreamPolicy {
    StreamPolicy::new(resident, bytes).unwrap()
}

#[test]
fn priority_admission_respects_resident_budget() {
    let mut stream = PriorityStream::new();
    stream.submit(request("a", 0.9, 100));
    stream.submit(request("b", 0.5, 100));
    stream.submit(request("c", 0.1, 100));
    let tick = stream.tick(&policy(2, 1000)).unwrap();
    assert_eq!(tick.admitted, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(tick.resident, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(stream.state_of("a"), Some(LoadState::Ready));
    assert!(stream.state_of("c").is_none());
    assert_eq!(stream.report(), stream.report());
}

#[test]
fn higher_priority_request_evicts_lower_priority_resident() {
    let mut stream = PriorityStream::new();
    stream.submit(request("a", 0.9, 100));
    stream.submit(request("b", 0.4, 100));
    stream.tick(&policy(2, 1000)).unwrap();
    stream.submit(request("c", 0.95, 100));
    let tick = stream.tick(&policy(2, 1000)).unwrap();
    assert!(tick.admitted.contains(&"c".to_string()));
    assert!(tick.evicted.iter().any(|entry| entry.id == "b"));
    assert!(!tick.resident.contains(&"b".to_string()));
    assert_eq!(stream.feedback(), stream.feedback());
}

#[test]
fn byte_budget_forces_eviction() {
    let mut stream = PriorityStream::new();
    stream.submit(request("a", 0.6, 600));
    let first = stream.tick(&policy(4, 1000)).unwrap();
    assert_eq!(first.resident, vec!["a".to_string()]);
    stream.submit(request("b", 0.9, 600));
    let second = stream.tick(&policy(4, 1000)).unwrap();
    assert_eq!(second.resident, vec!["b".to_string()]);
    assert!(second.evicted.iter().any(|entry| entry.id == "a"));
    assert!(StreamRequest::new("", "g", "l", 0.5, 1.0, 1).is_err());
    assert!(StreamPolicy::new(0, 10).is_err());
}

fn group(id: &str, distance: f64) -> LodGroup {
    LodGroup::new(
        id,
        k::math3d::Vec3::new(distance, 0.0, 0.0),
        vec![LodLevel::new("lod0", distance, 100).unwrap()],
    ).unwrap()
}

#[test]
fn lod_groups_feed_priority_stream() {
    let mut stream = PriorityStream::new();
    stream.submit_lod(&group("near", 1.0), 100).unwrap();
    stream.submit_lod(&group("far", 20.0), 100).unwrap();
    let tick = stream.tick(&policy(1, 1000)).unwrap();
    assert_eq!(tick.resident, vec!["near".to_string()]);
    assert!(tick.evicted.iter().any(|entry| entry.id == "far"));
}

#[test]
fn streaming_server_pumps_admitted_and_evicted_handles() {
    let dir = std::env::temp_dir().join(format!("keystone_priority_stream_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let a = dir.join("a.bin");
    let b = dir.join("b.bin");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    let mut paths = BTreeMap::new();
    paths.insert("a".to_string(), a.clone());
    paths.insert("b".to_string(), b.clone());

    let mut stream = PriorityStream::new();
    stream.submit(request("a", 0.9, 10));
    stream.submit(request("b", 0.2, 10));
    let first = stream.tick(&policy(1, 1000)).unwrap();
    let mut server = StreamingServer::new();
    assert_eq!(server.pump(&first, &paths), 1);
    assert_eq!(server.state_of("a"), Some(LoadState::Ready));
    assert_eq!(server.bytes_of("a"), Some(b"a".to_vec()));

    stream.submit(request("b", 0.95, 10));
    let second = stream.tick(&policy(1, 1000)).unwrap();
    server.pump(&second, &paths);
    assert_eq!(server.state_of("b"), Some(LoadState::Ready));
    assert!(server.bytes_of("a").is_none());
    let _ = std::fs::remove_dir_all(dir);
}
