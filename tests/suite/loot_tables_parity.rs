//! Deterministic loot table contracts (CPU-only).

use keystone as k;
use k::loot_tables::{LootEntry, LootGrant, LootRuntime, LootSettings, LootTable, Rarity};

fn settings(seed: u64, grant_capacity: usize) -> LootSettings {
    LootSettings::new(seed, 32, 64, grant_capacity, 8).unwrap()
}

fn table() -> LootTable {
    LootTable {
        id: 1,
        entries: vec![
            LootEntry {
                item: "alpha".to_string(), weight: 100,
                rarity: Rarity::Common, min_count: 1, max_count: 1,
            },
            LootEntry {
                item: "zulu".to_string(), weight: 1,
                rarity: Rarity::Rare, min_count: 2, max_count: 2,
            },
        ],
    }
}

#[test]
fn settings_round_trip_and_validation() {
    let s = settings(0xC0FFEE, 64);
    assert_eq!(LootSettings::from_json(&s.to_json()).unwrap(), s);
    assert_eq!(s.report()["max_tables"], 32);
    assert_eq!(s.report()["grant_capacity"], 64);
    let runtime = LootRuntime::new(s);
    assert_eq!(runtime.report()["tables"], 0);
    assert!(LootSettings::new(0xC0FFEE, 0, 64, 64, 8).is_err());
    assert!(LootSettings::new(0xC0FFEE, 32, 64, 0, 8).is_err());
}

#[test]
fn loot_replays() {
    let mut first = LootRuntime::new(settings(0xC0FFEE, 64));
    let mut replay = LootRuntime::new(settings(0xC0FFEE, 64));
    let entries = vec![
        LootEntry {
            item: "common".to_string(), weight: 1,
            rarity: Rarity::Common, min_count: 1, max_count: 2,
        },
        LootEntry {
            item: "rare".to_string(), weight: 1,
            rarity: Rarity::Rare, min_count: 1, max_count: 3,
        },
    ];
    first.add_table(LootTable { id: 1, entries: entries.clone() }).unwrap();
    replay.add_table(LootTable { id: 1, entries }).unwrap();
    for _ in 0..30 {
        first.roll(1).unwrap();
        replay.roll(1).unwrap();
    }
    assert_eq!(first.grants(), replay.grants());
    assert_eq!(first.report(), replay.report());
    assert_eq!(first.to_json(), replay.to_json());
    assert_eq!(LootRuntime::from_json(&first.to_json()).unwrap(), first);
    assert!(first.step(f64::NAN).is_err());
}

#[test]
fn engine_exposes_loot_tables() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.loot_report()["max_tables"], 32);
}

#[test]
fn pity_and_order_are_stable() {
    let mut a = LootRuntime::new(settings(0xC0FFEE, 8));
    let mut b = LootRuntime::new(settings(0xC0FFEE, 8));
    let mut c = LootRuntime::new(settings(0xC0FFEE + 1, 8));
    let mut reversed = table();
    reversed.entries.reverse();
    a.add_table(table()).unwrap();
    b.add_table(reversed).unwrap();
    c.add_table(table()).unwrap();

    let mut pity: Vec<LootGrant> = Vec::new();
    for _ in 0..30 {
        let grant = a.roll(1).unwrap();
        if grant.pity {
            pity.push(grant);
        }
        b.roll(1).unwrap();
        c.roll(1).unwrap();
    }
    assert_eq!(a.grants(), b.grants());
    assert_ne!(a.to_json(), c.to_json());
    assert!(!pity.is_empty());
    assert!(pity.iter().all(|grant| {
        grant.rarity == Rarity::Rare && grant.item == "zulu" && grant.count == 2
    }));
    assert!(a.grants().len() <= 8);
    assert!(a.grants().iter().any(|grant| grant.pity));
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "loot-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("loot-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> {
        Ok(())
    }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "loot-game".to_string() }
}
