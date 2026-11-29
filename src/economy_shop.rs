//! Deterministic shop and economy with atomic transactions and bounded history (CPU-only).
//!
//! Settings, items and runtime state are plain JSON values, so the same event
//! stream replays identically across runs. Every trade validates cost, funds
//! and stock before it touches state: a rejected buy or sell leaves currency,
//! stock and history byte for byte unchanged. The module owns its stock map,
//! has no InventoryRuntime dependency and no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One item listed for sale. Price is per unit; stock is the remaining units.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopItem {
    pub id: String,
    pub price: u64,
    pub stock: u32,
}

impl ShopItem {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "price": self.price, "stock": self.stock })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("shop item needs an id"))?;
        let price = read_u64(value, "price")?;
        let stock = read_u32(value, "stock")?;
        if id.trim().is_empty() || price == 0 {
            return Err(KeystoneError::invalid(
                "shop item needs a non-blank id and a non-zero price"));
        }
        Ok(Self { id: id.to_string(), price, stock })
    }
}

/// Validated capacities and opening balance used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopSettings {
    pub max_items: usize,
    pub max_transactions: usize,
    pub starting_currency: u64,
}

impl ShopSettings {
    pub fn new(max_items: usize, max_transactions: usize, starting_currency: u64) -> Result<Self> {
        if max_items == 0 || max_transactions == 0 {
            return Err(KeystoneError::invalid(
                "shop needs non-zero max_items and max_transactions"));
        }
        Ok(Self { max_items, max_transactions, starting_currency })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_items": self.max_items,
            "max_transactions": self.max_transactions,
            "starting_currency": self.starting_currency,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            read_usize(value, "max_items")?,
            read_usize(value, "max_transactions")?,
            read_u64(value, "starting_currency")?,
        )
    }

    pub fn report(&self) -> Value {
        json!({
            "max_items": self.max_items,
            "max_transactions": self.max_transactions,
            "starting_currency": self.starting_currency,
        })
    }
}

/// One completed trade. The cost is the currency moved; sold is true for buys.
#[derive(Debug, Clone, PartialEq)]
pub struct Transaction {
    pub tick: u64,
    pub item: String,
    pub count: u32,
    pub cost: u64,
    pub sold: bool,
}

impl Transaction {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick, "item": self.item, "count": self.count,
            "cost": self.cost, "sold": self.sold,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let item = value.get("item").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("shop transaction needs an item"))?;
        let sold = value.get("sold").and_then(Value::as_bool)
            .ok_or_else(|| KeystoneError::invalid("shop transaction needs a sold flag"))?;
        if item.trim().is_empty() {
            return Err(KeystoneError::invalid("shop transaction item must be non-blank"));
        }
        Ok(Self {
            tick: read_u64(value, "tick")?,
            item: item.to_string(),
            count: read_u32(value, "count")?,
            cost: read_u64(value, "cost")?,
            sold,
        })
    }
}

/// Fixed-capacity shop with a self-contained stock map and FIFO trade history.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopRuntime {
    settings: ShopSettings,
    items: BTreeMap<String, ShopItem>,
    currency: u64,
    transactions: Vec<Transaction>,
    tick: u64,
}

impl ShopRuntime {
    pub fn new(settings: ShopSettings) -> Self {
        let currency = settings.starting_currency;
        Self {
            settings,
            items: BTreeMap::new(),
            currency,
            transactions: Vec::new(),
            tick: 0,
        }
    }

    pub fn settings(&self) -> &ShopSettings { &self.settings }
    pub fn items(&self) -> &BTreeMap<String, ShopItem> { &self.items }
    pub fn currency(&self) -> u64 { self.currency }
    pub fn transactions(&self) -> &[Transaction] { &self.transactions }

    /// Append a trade and evict the oldest entries when history is full.
    fn record(&mut self, transaction: Transaction) -> Transaction {
        self.transactions.push(transaction.clone());
        while self.transactions.len() > self.settings.max_transactions {
            self.transactions.remove(0);
        }
        transaction
    }

    /// Register a listed item. Validation happens before insertion.
    pub fn add_item(&mut self, item: ShopItem) -> Result<()> {
        if item.id.trim().is_empty() {
            return Err(KeystoneError::invalid("shop item id must be non-blank"));
        }
        if item.price == 0 {
            return Err(KeystoneError::invalid("shop item price must be positive"));
        }
        if self.items.contains_key(&item.id) {
            return Err(KeystoneError::invalid(format!("shop item {} is already listed", item.id)));
        }
        if self.items.len() >= self.settings.max_items {
            return Err(KeystoneError::state("shop item capacity reached"));
        }
        self.items.insert(item.id.clone(), item);
        Ok(())
    }

    /// Buy units from the shop. Cost, funds and stock are all checked before
    /// currency, stock or history changes.
    pub fn buy(&mut self, id: &str, count: u32) -> Result<Transaction> {
        let item = self.items.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown shop item {id}")))?
            .clone();
        if count == 0 {
            return Err(KeystoneError::invalid("buy count must be positive"));
        }
        let cost = item.price.checked_mul(count as u64)
            .ok_or_else(|| KeystoneError::invalid("shop cost overflowed"))?;
        if self.currency < cost {
            return Err(KeystoneError::state(format!("not enough currency to buy {id}")));
        }
        if item.stock < count {
            return Err(KeystoneError::state(format!("not enough {id} in shop stock")));
        }
        let transaction = Transaction {
            tick: self.tick, item: id.to_string(), count, cost, sold: true,
        };
        self.currency -= cost;
        if let Some(stored) = self.items.get_mut(id) {
            stored.stock -= count;
        }
        Ok(self.record(transaction))
    }

    /// Sell units back to the shop at half the per-unit price (integer division).
    /// Payout and stock increases are checked before any state changes.
    pub fn sell(&mut self, id: &str, count: u32) -> Result<Transaction> {
        let item = self.items.get(id)
            .ok_or_else(|| KeystoneError::invalid(format!("unknown shop item {id}")))?
            .clone();
        if count == 0 {
            return Err(KeystoneError::invalid("sell count must be positive"));
        }
        let payout = (item.price / 2).checked_mul(count as u64)
            .ok_or_else(|| KeystoneError::invalid("shop payout overflowed"))?;
        let currency = self.currency.checked_add(payout)
            .ok_or_else(|| KeystoneError::state("shop currency overflowed"))?;
        let stock = item.stock.checked_add(count)
            .ok_or_else(|| KeystoneError::state("shop stock overflowed"))?;
        let transaction = Transaction {
            tick: self.tick, item: id.to_string(), count, cost: payout, sold: false,
        };
        self.currency = currency;
        if let Some(stored) = self.items.get_mut(id) {
            stored.stock = stock;
        }
        Ok(self.record(transaction))
    }

    /// Advance one deterministic tick; dt is validated but never used.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("shop dt must be positive and finite"));
        }
        self.tick = self.tick.checked_add(1)
            .ok_or_else(|| KeystoneError::state("shop tick overflowed"))?;
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "items": self.items.len(),
            "currency": self.currency,
            "transactions": self.transactions.len(),
            "max_items": self.settings.max_items,
            "max_transactions": self.settings.max_transactions,
            "starting_currency": self.settings.starting_currency,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "items": self.items.values().map(ShopItem::to_json).collect::<Vec<_>>(),
            "currency": self.currency,
            "transactions": self.transactions.iter().map(Transaction::to_json)
                .collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim after validating its schema and contents.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = read_u64(value, "schema")?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported shop snapshot schema"));
        }
        let settings = ShopSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("shop snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let items = value.get("items").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("shop items must be an array"))?;
        for entry in items {
            runtime.add_item(ShopItem::from_json(entry)?)?;
        }

        let transactions = value.get("transactions").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("shop transactions must be an array"))?;
        if transactions.len() > runtime.settings.max_transactions {
            return Err(KeystoneError::invalid("shop snapshot has too many transactions"));
        }
        runtime.transactions = transactions.iter().map(Transaction::from_json)
            .collect::<Result<Vec<_>>>()?;
        runtime.currency = read_u64(value, "currency")?;
        runtime.tick = read_u64(value, "tick")?;
        Ok(runtime)
    }
}

fn read_u64(value: &Value, key: &str) -> Result<u64> {
    value.get(key).and_then(Value::as_u64)
        .ok_or_else(|| KeystoneError::invalid(format!("shop {key} must be an unsigned integer")))
}

fn read_u32(value: &Value, key: &str) -> Result<u32> {
    let number = read_u64(value, key)?;
    if number > u32::MAX as u64 {
        Err(KeystoneError::invalid(format!("shop {key} must fit a u32")))
    } else {
        Ok(number as u32)
    }
}

fn read_usize(value: &Value, key: &str) -> Result<usize> {
    let number = read_u64(value, key)?;
    if number > usize::MAX as u64 {
        Err(KeystoneError::invalid(format!("shop {key} exceeds usize range")))
    } else {
        Ok(number as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(ShopSettings::new(0, 8, 100).is_err());
        assert!(ShopSettings::new(8, 0, 100).is_err());
        let settings = ShopSettings::new(8, 8, 100).unwrap();
        assert_eq!(settings.report()["max_items"], 8);
        assert_eq!(settings.report()["starting_currency"], 100);
    }

    #[test]
    fn buy_rejects_unknown_item() {
        let mut runtime = ShopRuntime::new(ShopSettings::new(4, 4, 100).unwrap());
        let before = runtime.to_json();
        assert!(runtime.buy("missing", 1).is_err());
        assert_eq!(runtime.to_json(), before);
    }
}
