//! Deterministic archetype/chunk ECS storage with change detection.
//!
//! Dense, chunked tier alongside the sparse-set World: entities with the same
//! component set share an archetype, each storing fixed-size column chunks.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

pub const CHUNK_SIZE: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntityId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchetypeId(pub usize);

#[derive(Debug, Clone, PartialEq)]
struct Chunk {
    len: usize,
    columns: BTreeMap<String, Vec<f64>>,
    ticks: BTreeMap<String, Vec<u64>>,
}

impl Chunk {
    fn new(components: &[String], strides: &BTreeMap<String, usize>) -> Self {
        let mut columns = BTreeMap::new();
        let mut ticks = BTreeMap::new();
        for name in components {
            columns.insert(name.clone(), vec![0.0; CHUNK_SIZE * strides[name]]);
            ticks.insert(name.clone(), vec![0; CHUNK_SIZE]);
        }
        Self { len: 0, columns, ticks }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Archetype {
    id: ArchetypeId,
    components: Vec<String>,
    chunks: Vec<Chunk>,
}

/// Dense archetype-based component store.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchetypeWorld {
    schemas: BTreeMap<String, usize>,
    archetypes: Vec<Archetype>,
    locations: BTreeMap<EntityId, (ArchetypeId, usize, usize)>,
    tick: u64,
    next_entity: u64,
}

impl Default for ArchetypeWorld {
    fn default() -> Self {
        Self { schemas: BTreeMap::new(), archetypes: Vec::new(), locations: BTreeMap::new(),
            tick: 0, next_entity: 1 }
    }
}

impl ArchetypeWorld {
    pub fn new() -> Self { Self::default() }

    pub fn register(&mut self, name: &str, stride: usize) -> Result<()> {
        if name.trim().is_empty() || stride == 0 { return Err(KeystoneError::invalid("component needs a name and stride")); }
        self.schemas.insert(name.to_string(), stride);
        Ok(())
    }

    pub fn tick(&self) -> u64 { self.tick }
    pub fn len(&self) -> usize { self.locations.len() }
    pub fn is_empty(&self) -> bool { self.locations.is_empty() }
    pub fn archetype_count(&self) -> usize { self.archetypes.len() }

    fn find_archetype(&self, components: &[String]) -> Option<ArchetypeId> {
        self.archetypes.iter().find(|a| a.components == components).map(|a| a.id)
    }

    fn ensure_archetype(&mut self, components: &[String]) -> Result<ArchetypeId> {
        for name in components {
            if !self.schemas.contains_key(name) {
                return Err(KeystoneError::invalid(format!("unregistered component: {name}")));
            }
        }
        if let Some(id) = self.find_archetype(components) { return Ok(id); }
        let id = ArchetypeId(self.archetypes.len());
        self.archetypes.push(Archetype {
            id, components: components.to_vec(), chunks: Vec::new(),
        });
        Ok(id)
    }

    /// Spawn an entity with exactly the named components.
    pub fn spawn(&mut self, components: &[&str]) -> Result<EntityId> {
        let mut names: Vec<String> = components.iter().map(|name| name.to_string()).collect();
        names.sort();
        names.dedup();
        let id = self.ensure_archetype(&names)?;
        let archetype = &mut self.archetypes[id.0];
        if archetype.chunks.is_empty() || archetype.chunks.last().unwrap().len == CHUNK_SIZE {
            archetype.chunks.push(Chunk::new(&names, &self.schemas));
        }
        let chunk_index = archetype.chunks.len() - 1;
        let row = archetype.chunks[chunk_index].len;
        for name in &names {
            archetype.chunks[chunk_index].ticks.get_mut(name).unwrap()[row] = self.tick;
        }
        archetype.chunks[chunk_index].len += 1;
        let entity = EntityId(self.next_entity);
        self.next_entity += 1;
        self.locations.insert(entity, (id, chunk_index, row));
        Ok(entity)
    }

    pub fn archetype_of(&self, entity: EntityId) -> Option<ArchetypeId> {
        self.locations.get(&entity).map(|location| location.0)
    }

    pub fn get(&self, entity: EntityId, component: &str) -> Option<&[f64]> {
        let (archetype, chunk, row) = self.locations.get(&entity)?;
        let stride = self.schemas.get(component)?;
        let column = self.archetypes[archetype.0].chunks[*chunk].columns.get(component)?;
        Some(&column[row * stride..(row + 1) * stride])
    }

    /// Write a component value and bump that row's change tick.
    pub fn set(&mut self, entity: EntityId, component: &str, values: &[f64]) -> Result<()> {
        let stride = *self.schemas.get(component)
            .ok_or_else(|| KeystoneError::invalid("unregistered component"))?;
        if values.len() != stride { return Err(KeystoneError::invalid("component value has the wrong stride")); }
        let (archetype, chunk, row) = *self.locations.get(&entity)
            .ok_or_else(|| KeystoneError::invalid("unknown entity"))?;
        let data = self.archetypes[archetype.0].chunks[chunk].columns.get_mut(component)
            .ok_or_else(|| KeystoneError::invalid("entity lacks that component"))?;
        let start = row * stride;
        data[start..start + stride].copy_from_slice(values);
        self.tick += 1;
        self.archetypes[archetype.0].chunks[chunk].ticks.get_mut(component).unwrap()[row] = self.tick;
        Ok(())
    }

    /// Entities whose component changed after a given tick, in stable id order.
    pub fn modified_since(&self, component: &str, since: u64) -> Vec<EntityId> {
        if !self.schemas.contains_key(component) { return Vec::new(); }
        let mut found = Vec::new();
        for (entity, (archetype, chunk, row)) in &self.locations {
            if let Some(ticks) = self.archetypes[archetype.0].chunks[*chunk].ticks.get(component) {
                if ticks[*row] > since { found.push(*entity); }
            }
        }
        found
    }

    fn detach(&mut self, entity: EntityId) -> Result<(Vec<String>, BTreeMap<String, Vec<f64>>)> {
        let (archetype, chunk, row) = *self.locations.get(&entity)
            .ok_or_else(|| KeystoneError::invalid("unknown entity"))?;
        let names = self.archetypes[archetype.0].components.clone();
        let mut values = BTreeMap::new();
        for name in &names {
            let stride = self.schemas[name];
            let source = self.archetypes[archetype.0].chunks[chunk].columns[name][row * stride..(row + 1) * stride].to_vec();
            values.insert(name.clone(), source);
        }
        let last_row = self.archetypes[archetype.0].chunks[chunk].len - 1;
        if row != last_row {
            for name in &names {
                let stride = self.schemas[name];
                let column = self.archetypes[archetype.0].chunks[chunk].columns.get_mut(name).unwrap();
                for offset in 0..stride { column[row * stride + offset] = column[last_row * stride + offset]; }
                let ticks = self.archetypes[archetype.0].chunks[chunk].ticks.get_mut(name).unwrap();
                ticks[row] = ticks[last_row];
            }
            let moved: Vec<EntityId> = self.locations.iter()
                .filter(|(_, location)| location.0 == archetype && location.1 == chunk && location.2 == last_row)
                .map(|(id, _)| *id).collect();
            for moved_entity in moved { self.locations.insert(moved_entity, (archetype, chunk, row)); }
        }
        self.archetypes[archetype.0].chunks[chunk].len -= 1;
        self.locations.remove(&entity);
        Ok((names, values))
    }

    /// Move an entity to an archetype that also has the named component.
    pub fn add_component(&mut self, entity: EntityId, component: &str) -> Result<()> {
        if !self.schemas.contains_key(component) { return Err(KeystoneError::invalid("unregistered component")); }
        if self.get(entity, component).is_some() { return Ok(()); }
        let (mut names, mut values) = self.detach(entity)?;
        names.push(component.to_string());
        names.sort();
        let id = self.ensure_archetype(&names)?;
        values.insert(component.to_string(), vec![0.0; self.schemas[component]]);
        self.attach(entity, id, values);
        Ok(())
    }

    /// Move an entity to an archetype without the named component.
    pub fn remove_component(&mut self, entity: EntityId, component: &str) -> Result<()> {
        if self.get(entity, component).is_none() { return Ok(()); }
        let (mut names, mut values) = self.detach(entity)?;
        names.retain(|name| name != component);
        values.remove(component);
        let id = self.ensure_archetype(&names)?;
        self.attach(entity, id, values);
        Ok(())
    }

    fn attach(&mut self, entity: EntityId, archetype: ArchetypeId, values: BTreeMap<String, Vec<f64>>) {
        let data = &mut self.archetypes[archetype.0];
        if data.chunks.is_empty() || data.chunks.last().unwrap().len == CHUNK_SIZE {
            let names = data.components.clone();
            data.chunks.push(Chunk::new(&names, &self.schemas));
        }
        let chunk_index = data.chunks.len() - 1;
        let row = data.chunks[chunk_index].len;
        for (name, value) in values {
            if let Some(column) = data.chunks[chunk_index].columns.get_mut(&name) {
                let start = row * self.schemas[&name];
                column[start..start + value.len()].copy_from_slice(&value);
            }
            if let Some(ticks) = data.chunks[chunk_index].ticks.get_mut(&name) { ticks[row] = self.tick; }
        }
        data.chunks[chunk_index].len += 1;
        self.locations.insert(entity, (archetype, chunk_index, row));
    }

    pub fn despawn(&mut self, entity: EntityId) -> bool { self.detach(entity).is_ok() }

    pub fn report(&self) -> Value {
        json!({
            "entities": self.len(), "archetypes": self.archetype_count(),
            "chunks": self.archetypes.iter().map(|a| a.chunks.len()).sum::<usize>(),
            "tick": self.tick,
        })
    }
}

/// Deterministic partition of chunk indices across workers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkScheduler { pub workers: usize }

impl ChunkScheduler {
    pub fn new(workers: usize) -> Self { Self { workers: workers.max(1) } }
    pub fn partition(&self, chunks: usize) -> Vec<Vec<usize>> {
        let mut batches = vec![Vec::new(); self.workers];
        for index in 0..chunks { batches[index % self.workers].push(index); }
        batches
    }
}

/// Run a pure map over values in deterministic parallel batches.
pub fn parallel_map<F>(values: &[f64], workers: usize, function: F) -> Vec<f64>
where F: Fn(f64) -> f64 + Send + Sync {
    let batches = ChunkScheduler::new(workers).partition(values.len());
    let mut results = vec![0.0; values.len()];
    let computed: Vec<(Vec<usize>, Vec<f64>)> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for batch in batches {
            if batch.is_empty() { continue; }
            let values = values;
            let function = &function;
            handles.push(scope.spawn(move || {
                let output: Vec<f64> = batch.iter().map(|index| function(values[*index])).collect();
                (batch, output)
            }));
        }
        handles.into_iter().filter_map(|handle| handle.join().ok()).collect()
    });
    for (batch, output) in computed {
        for (index, value) in batch.into_iter().zip(output) { results[index] = value; }
    }
    results
}

/// Measured archetype benchmark report.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchetypeBenchmark {
    pub label: String,
    pub entities: usize,
    pub workers: usize,
    pub median_ns: u128,
}

impl Default for ArchetypeBenchmark {
    fn default() -> Self { Self { label: "archetype".to_string(), entities: 0, workers: 1, median_ns: 0 } }
}

impl ArchetypeBenchmark {
    pub fn report(&self) -> Value {
        json!({"label": self.label, "entities": self.entities,
            "workers": self.workers, "median_ns": self.median_ns})
    }
}

pub fn benchmark_archetype(entities: usize, workers: usize) -> ArchetypeBenchmark {
    let mut samples = Vec::new();
    for _ in 0..3 {
        let mut fresh = ArchetypeWorld::new();
        let _ = fresh.register("position", 3);
        let start = Instant::now();
        for _ in 0..entities { let _ = fresh.spawn(&["position"]); }
        let values: Vec<f64> = (0..entities).map(|index| index as f64).collect();
        let mapped = parallel_map(&values, workers, |value| value * 2.0);
        let _ = mapped.len();
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort_unstable();
    ArchetypeBenchmark { label: "archetype".to_string(), entities, workers,
        median_ns: samples[samples.len() / 2] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_scheduler_handles_empty_input() {
        assert!(ChunkScheduler::new(4).partition(0).iter().all(|batch| batch.is_empty()));
    }

    #[test]
    fn archetype_report_is_stable() {
        assert_eq!(ArchetypeWorld::new().report(), ArchetypeWorld::new().report());
    }
}
