//! Deterministic crafting with atomic input consumption and a FIFO job queue.
//!
//! Recipes, settings and runtime state are plain JSON values, so the same event
//! stream replays identically across runs. A step that cannot afford the next
//! recipe leaves stock and queue byte for byte unchanged and emits no job.
//! The module is pure in-memory state: it owns its stock map and has no
//! InventoryRuntime dependency and no GPU path.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const SCHEMA_VERSION: u32 = 1;

/// One required ingredient. Counts are always positive.
#[derive(Debug, Clone, PartialEq)]
pub struct Ingredient {
    pub item: String,
    pub count: u32,
}

impl Ingredient {
    pub fn to_json(&self) -> Value {
        json!({ "item": self.item, "count": self.count })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let item = value.get("item").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("ingredient needs an item"))?;
        let count = value.get("count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("ingredient needs a count"))?;
        if count == 0 || count > u32::MAX as u64 {
            return Err(KeystoneError::invalid("ingredient count must fit a non-zero u32"));
        }
        Ok(Self { item: item.to_string(), count: count as u32 })
    }
}

/// An authored recipe. Inputs are kept sorted by item ascending so consumption
/// order is stable regardless of authoring order.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub id: u32,
    pub inputs: Vec<Ingredient>,
    pub output: String,
    pub output_count: u32,
    pub duration_ticks: u64,
}

impl Recipe {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "inputs": self.inputs.iter().map(Ingredient::to_json).collect::<Vec<_>>(),
            "output": self.output,
            "output_count": self.output_count,
            "duration_ticks": self.duration_ticks,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("recipe needs an id"))?;
        if id > u32::MAX as u64 {
            return Err(KeystoneError::invalid("recipe id must fit a u32"));
        }
        let inputs = value.get("inputs").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("recipe inputs must be an array"))?
            .iter().map(Ingredient::from_json).collect::<Result<Vec<_>>>()?;
        let output = value.get("output").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("recipe needs an output"))?;
        let output_count = value.get("output_count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("recipe needs an output_count"))?;
        let duration_ticks = value.get("duration_ticks").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("recipe needs a duration_ticks"))?;
        if output.trim().is_empty()
            || output_count == 0 || output_count > u32::MAX as u64
            || duration_ticks == 0
            || inputs.iter().any(|ingredient| ingredient.count == 0)
        {
            return Err(KeystoneError::invalid(
                "recipe needs a non-blank output, positive counts and duration"));
        }
        Ok(Self {
            id: id as u32, inputs, output: output.to_string(),
            output_count: output_count as u32, duration_ticks,
        })
    }
}

/// Validated limits used at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct CraftSettings {
    pub max_recipes: usize,
    pub queue_capacity: usize,
}

impl CraftSettings {
    pub fn new(max_recipes: usize, queue_capacity: usize) -> Result<Self> {
        if max_recipes == 0 || queue_capacity == 0 {
            return Err(KeystoneError::invalid(
                "crafting needs non-zero max_recipes and queue_capacity"));
        }
        Ok(Self { max_recipes, queue_capacity })
    }

    pub fn to_json(&self) -> Value {
        json!({ "max_recipes": self.max_recipes, "queue_capacity": self.queue_capacity })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_recipes = value.get("max_recipes").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("crafting settings need max_recipes"))?;
        let queue_capacity = value.get("queue_capacity").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("crafting settings need queue_capacity"))?;
        if max_recipes > usize::MAX as u64 || queue_capacity > usize::MAX as u64 {
            return Err(KeystoneError::invalid("crafting settings exceed usize range"));
        }
        Self::new(max_recipes as usize, queue_capacity as usize)
    }

    pub fn report(&self) -> Value {
        json!({ "max_recipes": self.max_recipes, "queue_capacity": self.queue_capacity })
    }
}

/// A completed craft emitted by a step, tagged with its completion tick.
#[derive(Debug, Clone, PartialEq)]
pub struct CraftJob {
    pub tick: u64,
    pub recipe_id: u32,
    pub output: String,
    pub count: u32,
}

impl CraftJob {
    pub fn to_json(&self) -> Value {
        json!({
            "tick": self.tick, "recipe_id": self.recipe_id,
            "output": self.output, "count": self.count,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("craft job needs a tick"))?;
        let recipe_id = value.get("recipe_id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("craft job needs a recipe_id"))?;
        let output = value.get("output").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("craft job needs an output"))?;
        let count = value.get("count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("craft job needs a count"))?;
        if recipe_id > u32::MAX as u64 || count == 0 || count > u32::MAX as u64
            || output.trim().is_empty()
        {
            return Err(KeystoneError::invalid("craft job has invalid fields"));
        }
        Ok(Self {
            tick, recipe_id: recipe_id as u32, output: output.to_string(), count: count as u32,
        })
    }
}

/// Fixed-capacity crafting runtime with a FIFO queue of recipe ids.
#[derive(Debug, Clone, PartialEq)]
pub struct CraftRuntime {
    settings: CraftSettings,
    recipes: BTreeMap<u32, Recipe>,
    stock: BTreeMap<String, u32>,
    queue: Vec<u32>,
    jobs: Vec<CraftJob>,
    tick: u64,
}

impl CraftRuntime {
    pub fn new(settings: CraftSettings) -> Self {
        Self {
            settings, recipes: BTreeMap::new(), stock: BTreeMap::new(),
            queue: Vec::new(), jobs: Vec::new(), tick: 0,
        }
    }

    pub fn settings(&self) -> &CraftSettings { &self.settings }
    pub fn recipes(&self) -> &BTreeMap<u32, Recipe> { &self.recipes }
    pub fn stock(&self) -> &BTreeMap<String, u32> { &self.stock }
    pub fn queue(&self) -> &[u32] { &self.queue }
    pub fn jobs(&self) -> &[CraftJob] { &self.jobs }

    /// Register a recipe. Validation happens before insertion; inputs are
    /// sorted by item ascending for deterministic consumption.
    pub fn define_recipe(&mut self, recipe: Recipe) -> Result<()> {
        if recipe.output.trim().is_empty() {
            return Err(KeystoneError::invalid("recipe output must be non-blank"));
        }
        if recipe.output_count == 0 || recipe.duration_ticks == 0 {
            return Err(KeystoneError::invalid(
                "recipe output_count and duration_ticks must be positive"));
        }
        if recipe.inputs.iter().any(|ingredient| ingredient.count == 0) {
            return Err(KeystoneError::invalid("recipe input counts must be positive"));
        }
        if self.recipes.contains_key(&recipe.id) {
            return Err(KeystoneError::invalid(format!("recipe {} is already defined", recipe.id)));
        }
        if self.recipes.len() >= self.settings.max_recipes {
            return Err(KeystoneError::state("crafting recipe capacity reached"));
        }
        let mut recipe = recipe;
        recipe.inputs.sort_by(|left, right| left.item.cmp(&right.item));
        self.recipes.insert(recipe.id, recipe);
        Ok(())
    }

    /// Add units of an item to this runtime's own stock map.
    pub fn add_stock(&mut self, item: String, count: u32) -> Result<()> {
        if item.trim().is_empty() || count == 0 {
            return Err(KeystoneError::invalid("stock item must be non-blank with a positive count"));
        }
        let next = self.stock.get(&item).copied().unwrap_or(0)
            .checked_add(count)
            .ok_or_else(|| KeystoneError::invalid("stock count overflowed"))?;
        self.stock.insert(item, next);
        Ok(())
    }

    /// Append a known recipe id to the FIFO queue.
    pub fn enqueue(&mut self, recipe_id: u32) -> Result<()> {
        if !self.recipes.contains_key(&recipe_id) {
            return Err(KeystoneError::invalid(format!("recipe {recipe_id} is not defined")));
        }
        if self.queue.len() >= self.settings.queue_capacity {
            return Err(KeystoneError::state("crafting queue is full"));
        }
        self.queue.push(recipe_id);
        Ok(())
    }

    /// Advance one tick. The first queued recipe is crafted only when every
    /// input is available; otherwise stock, queue and jobs stay unchanged.
    pub fn step(&mut self) -> Result<Value> {
        self.tick += 1;
        if let Some(&recipe_id) = self.queue.first() {
            let recipe = self.recipes.get(&recipe_id)
                .ok_or_else(|| KeystoneError::state("queue refers to an unknown recipe"))?
                .clone();
            let mut planned = self.stock.clone();
            let mut affordable = true;
            for ingredient in &recipe.inputs {
                match planned.get(&ingredient.item).copied().unwrap_or(0)
                    .checked_sub(ingredient.count)
                {
                    Some(0) => { planned.remove(&ingredient.item); }
                    Some(left) => { planned.insert(ingredient.item.clone(), left); }
                    None => { affordable = false; break; }
                }
            }
            if affordable {
                let produced = planned.get(&recipe.output).copied().unwrap_or(0)
                    .checked_add(recipe.output_count)
                    .ok_or_else(|| KeystoneError::state("crafting output count overflowed"))?;
                planned.insert(recipe.output.clone(), produced);
                self.stock = planned;
                self.jobs.push(CraftJob {
                    tick: self.tick,
                    recipe_id: recipe.id,
                    output: recipe.output,
                    count: recipe.output_count,
                });
                self.queue.remove(0);
            }
        }
        Ok(self.report())
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION, "tick": self.tick,
            "recipes": self.recipes.len(), "stock": self.stock.len(),
            "queued": self.queue.len(), "jobs": self.jobs.len(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "recipes": self.recipes.values().map(Recipe::to_json).collect::<Vec<_>>(),
            "stock": self.stock.iter()
                .map(|(item, count)| json!({ "item": item, "count": count }))
                .collect::<Vec<_>>(),
            "queue": self.queue,
            "jobs": self.jobs.iter().map(CraftJob::to_json).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }

    /// Restore a snapshot verbatim after validating its schema and contents.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("crafting snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported crafting schema"));
        }
        let settings = CraftSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("crafting snapshot needs settings"))?)?;
        let mut runtime = Self::new(settings);

        let recipes = value.get("recipes").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("crafting recipes must be an array"))?;
        for entry in recipes {
            runtime.define_recipe(Recipe::from_json(entry)?)?;
        }

        let stock = value.get("stock").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("crafting stock must be an array"))?;
        for entry in stock {
            let item = entry.get("item").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("crafting stock entry needs an item"))?;
            let count = entry.get("count").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("crafting stock entry needs a count"))?;
            if count == 0 || count > u32::MAX as u64 {
                return Err(KeystoneError::invalid("crafting stock count must fit a non-zero u32"));
            }
            runtime.add_stock(item.to_string(), count as u32)?;
        }

        let queue = value.get("queue").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("crafting queue must be an array"))?;
        for entry in queue {
            let id = entry.as_u64()
                .ok_or_else(|| KeystoneError::invalid("crafting queue entry must be a recipe id"))?;
            if id > u32::MAX as u64 {
                return Err(KeystoneError::invalid("crafting queue id must fit a u32"));
            }
            runtime.enqueue(id as u32)?;
        }

        let jobs = value.get("jobs").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("crafting jobs must be an array"))?;
        runtime.jobs = jobs.iter().map(CraftJob::from_json).collect::<Result<Vec<_>>>()?;
        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("crafting snapshot needs a tick"))?;
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_zero_capacity() {
        assert!(CraftSettings::new(0, 8).is_err());
        assert!(CraftSettings::new(8, 0).is_err());
        assert_eq!(CraftSettings::new(8, 8).unwrap().report()["queue_capacity"], 8);
    }

    #[test]
    fn recipe_rejects_zero_count() {
        let mut runtime = CraftRuntime::new(CraftSettings::new(4, 4).unwrap());
        let valid = Recipe {
            id: 1,
            inputs: vec![Ingredient { item: "wood".to_string(), count: 2 }],
            output: "plank".to_string(), output_count: 1, duration_ticks: 1,
        };
        let mut zero_output = valid.clone();
        zero_output.output_count = 0;
        assert!(runtime.define_recipe(zero_output).is_err());
        let mut zero_duration = valid.clone();
        zero_duration.duration_ticks = 0;
        assert!(runtime.define_recipe(zero_duration).is_err());
        let mut zero_input = valid.clone();
        zero_input.inputs[0].count = 0;
        assert!(runtime.define_recipe(zero_input).is_err());
        runtime.define_recipe(valid.clone()).unwrap();
        assert!(runtime.define_recipe(valid).is_err());
        assert_eq!(runtime.recipes().len(), 1);
    }
}
