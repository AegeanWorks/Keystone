//! Deterministic network link impairment simulator contracts.

use keystone as k;
use k::net_sim::{LinkSettings, LinkSimulator};
use serde_json::json;

fn settings(seed: u64) -> LinkSettings {
    LinkSettings::new(2, 1, 50, 1, 64, seed).unwrap()
}

fn replay(seed: u64) -> (serde_json::Value, serde_json::Value, Vec<u8>) {
    let mut sim = LinkSimulator::new(settings(seed));
    for tick in 0..8u64 {
        for offset in 0..2u64 {
            let sequence = tick * 2 + offset;
            let _ = sim.send(sequence, vec![sequence as u8; 4]).unwrap();
        }
        assert!(sim.step().unwrap().is_object());
    }
    let report = sim.report();
    let encoded = sim.to_json();
    let bytes = sim.drain().iter()
        .flat_map(|packet| packet.payload.iter().copied())
        .collect();
    (report, encoded, bytes)
}

#[test]
fn settings_serialize_and_validate() {
    let settings = LinkSettings::new(2, 1, 50, 1, 64, 0xC0FFEE).unwrap();
    assert_eq!(LinkSettings::from_json(&settings.to_json()).unwrap(), settings);
    assert_eq!(settings.report()["schema"], 1);
    assert_eq!(settings.report()["loss_permille"], 50);
    assert_eq!(settings.report()["max_in_flight"], 64);
    assert!(LinkSettings::new(2, 1, 1001, 1, 64, 7).is_err());
    assert!(LinkSettings::new(2, 1, 50, 5, 4, 7).is_err());
}

#[test]
fn link_replays_deterministically() {
    let (first_report, first_json, first_bytes) = replay(0xC0FFEE);
    let (second_report, second_json, second_bytes) = replay(0xC0FFEE);
    assert_eq!(first_report, second_report);
    assert_eq!(first_json, second_json);
    assert_eq!(first_bytes, second_bytes);
}

#[test]
fn loss_and_reorder_are_deterministic() {
    fn run(seed: u64) -> LinkSimulator {
        let settings = LinkSettings::new(3, 2, 200, 4, 64, seed).unwrap();
        let mut sim = LinkSimulator::new(settings);
        for sequence in 0..60 {
            let _ = sim.send(sequence, vec![sequence as u8; 4]);
        }
        for _ in 0..8 { sim.step().unwrap(); }
        sim
    }

    let first = run(9);
    let replay = run(9);
    let different = run(10);
    let sequences = |sim: &LinkSimulator| sim.delivered().iter()
        .map(|packet| packet.sequence).collect::<Vec<_>>();
    assert_eq!(sequences(&first), sequences(&replay));
    assert_eq!(first.dropped(), replay.dropped());
    assert_eq!(first.reordered(), replay.reordered());
    assert_ne!(first.to_json()["state"], different.to_json()["state"]);

    let flood_settings = LinkSettings::new(1000, 0, 0, 1, 4, 1).unwrap();
    let mut flood = LinkSimulator::new(flood_settings);
    for sequence in 0..200 {
        assert!(flood.send(sequence, vec![sequence as u8]).unwrap());
    }
    let report = flood.report();
    assert!(report["dropped"].as_u64().unwrap() > 0);
    assert!(report["inflight"].as_u64().unwrap() <= 4);
}

#[test]
fn engine_exposes_net_sim() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.net_sim_report()["schema"], 1);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "net-sim-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("net-sim-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "net-sim-game".to_string() }
}
