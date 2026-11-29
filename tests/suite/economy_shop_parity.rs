//! Deterministic shop parity: settings, atomic trades, replay, engine exposure
//! and insertion-order independence.

use keystone as k;
use k::economy_shop::{ShopItem, ShopRuntime, ShopSettings};

fn settings() -> ShopSettings {
    ShopSettings::new(16, 64, 1000).unwrap()
}

fn potion() -> ShopItem {
    ShopItem { id: "potion".to_string(), price: 25, stock: 10 }
}

fn sword() -> ShopItem {
    ShopItem { id: "sword".to_string(), price: 100, stock: 3 }
}

fn shop(items: &[ShopItem]) -> ShopRuntime {
    let mut runtime = ShopRuntime::new(settings());
    for item in items {
        runtime.add_item(item.clone()).unwrap();
    }
    runtime
}

#[test]
fn settings_serialize_and_validate() {
    let settings = settings();
    let replay = ShopSettings::from_json(&settings.to_json()).unwrap();
    assert_eq!(replay, settings);
    assert_eq!(settings.report()["starting_currency"], 1000);
    assert_eq!(settings.report()["max_items"], 16);
    assert!(ShopSettings::new(0, 64, 1000).is_err());
    assert!(ShopSettings::new(16, 0, 1000).is_err());
}

#[test]
fn buy_sell_is_deterministic_and_atomic() {
    let mut first = shop(&[potion(), sword()]);
    let mut second = shop(&[potion(), sword()]);
    for runtime in [&mut first, &mut second] {
        let bought = runtime.buy("potion", 2).unwrap();
        assert!(bought.sold);
        assert_eq!(bought.cost, 50);
        assert_eq!(bought.item, "potion");
        assert_eq!(runtime.currency(), 950);
        assert_eq!(runtime.items()["potion"].stock, 8);

        let sold = runtime.sell("potion", 1).unwrap();
        assert!(!sold.sold);
        assert_eq!(sold.cost, 12);
        assert_eq!(runtime.currency(), 962);
        assert_eq!(runtime.items()["potion"].stock, 9);

        let before = runtime.to_json();
        assert!(runtime.buy("missing", 1).is_err());
        assert!(runtime.buy("potion", 0).is_err());
        assert!(runtime.buy("potion", 100).is_err());
        assert!(runtime.sell("missing", 1).is_err());
        assert!(runtime.sell("sword", 0).is_err());
        assert!(runtime.step(f64::NAN).is_err());
        assert!(runtime.step(-1.0).is_err());
        assert_eq!(runtime.to_json(), before);
    }
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.transactions().len(), 2);
    assert_eq!(first.transactions()[0].cost, 50);
    assert_eq!(first.transactions()[1].cost, 12);
}

#[test]
fn shop_replays_with_reversed_insertion_order() {
    let forward = vec![potion(), sword()];
    let reversed = vec![sword(), potion()];
    let mut first = shop(&forward);
    let mut second = shop(&reversed);
    assert_eq!(first.to_json(), second.to_json());

    for runtime in [&mut first, &mut second] {
        runtime.buy("potion", 2).unwrap();
        runtime.sell("sword", 1).unwrap();
        for _ in 0..3 {
            runtime.step(1.0 / 60.0).unwrap();
        }
    }
    assert_eq!(first.report(), second.report());
    assert_eq!(first.to_json(), second.to_json());
    assert_eq!(first.report()["tick"], 3);

    let replay = ShopRuntime::from_json(&first.to_json()).unwrap();
    assert_eq!(replay.to_json(), first.to_json());
    assert_eq!(replay.report(), first.report());
    assert_eq!(replay.currency(), first.currency());
    assert_eq!(replay.items(), first.items());
    assert_eq!(replay.transactions(), first.transactions());
}

#[test]
fn engine_exposes_economy_shop() {
    let engine = k::engine::Engine::new(TestGame, None).unwrap();
    assert_eq!(engine.shop_report()["max_items"], 16);
    assert_eq!(engine.shop_report()["starting_currency"], 1000);
}

struct TestGame;
impl k::plugin::GameModule for TestGame {
    fn name(&self) -> &str { "shop-game" }
    fn build_scene(&self) -> k::error::Result<k::scene::Scene> {
        Ok(k::scene::Scene::new("shop-game"))
    }
    fn update(&mut self, _dt: f64, _actions: &k::input::ActionState) -> k::error::Result<()> { Ok(()) }
    fn snapshot(&self) -> serde_json::Value { serde_json::json!({}) }
    fn actions(&self) -> serde_json::Value { serde_json::json!({"axes": []}) }
    fn status(&self) -> String { "shop-game".to_string() }
}
