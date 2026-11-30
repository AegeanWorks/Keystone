//! Deterministic crafting station queue (CPU-only).
//!
//! Complements `crafting`: each queued job carries a remaining duration in
//! seconds and is advanced by `step(dt)` at a fixed `speed`. Recipes, jobs,
//! outputs and reports are plain JSON values so the same event stream replays
//! identically across runs. Pure in-memory state: no GPU path, no external
//! system dependencies.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

const SCHEMA_VERSION: u32 = 1;

/// One queued craft with the work still outstanding.
#[derive(Debug, Clone, PartialEq)]
pub struct StationJob {
    pub id: u32,
    pub recipe: String,
    pub remaining: f64,
    pub output: String,
    pub count: u32,
}

impl StationJob {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "recipe": self.recipe,
            "remaining": self.remaining,
            "output": self.output,
            "count": self.count,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("station job needs an id"))?;
        let recipe = value.get("recipe").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("station job needs a recipe"))?;
        let remaining = value.get("remaining").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("station job needs a remaining duration"))?;
        let output = value.get("output").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("station job needs an output"))?;
        let count = value.get("count").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("station job needs a count"))?;
        if id > u32::MAX as u64 || count == 0 || count > u32::MAX as u64
            || recipe.trim().is_empty() || output.trim().is_empty()
            || !remaining.is_finite() || remaining <= 0.0
        {
            return Err(KeystoneError::invalid("station job has invalid fields"));
        }
        Ok(Self {
            id: id as u32,
            recipe: recipe.to_string(),
            remaining,
            output: output.to_string(),
            count: count as u32,
        })
    }
}

/// Validated limits fixed at construction time.
#[derive(Debug, Clone, PartialEq)]
pub struct StationSettings {
    pub max_jobs: usize,
    pub speed: f64,
    pub max_outputs: usize,
}

impl StationSettings {
    pub fn new(max_jobs: usize, speed: f64, max_outputs: usize) -> Result<Self> {
        if max_jobs == 0 || max_outputs == 0 {
            return Err(KeystoneError::invalid(
                "station needs non-zero max_jobs and max_outputs"));
        }
        if !speed.is_finite() || speed <= 0.0 {
            return Err(KeystoneError::invalid("station speed must be finite and positive"));
        }
        Ok(Self { max_jobs, speed, max_outputs })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "max_jobs": self.max_jobs,
            "speed": self.speed,
            "max_outputs": self.max_outputs,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let max_jobs = value.get("max_jobs").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("station settings need max_jobs"))?;
        let speed = value.get("speed").and_then(Value::as_f64)
            .ok_or_else(|| KeystoneError::invalid("station settings need speed"))?;
        let max_outputs = value.get("max_outputs").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("station settings need max_outputs"))?;
        if max_jobs > usize::MAX as u64 || max_outputs > usize::MAX as u64 {
            return Err(KeystoneError::invalid("station settings exceed usize range"));
        }
        Self::new(max_jobs as usize, speed, max_outputs as usize)
    }

    pub fn report(&self) -> Value {
        json!({ "max_jobs": self.max_jobs, "speed": self.speed })
    }
}

/// Fixed-capacity station runtime with a FIFO job queue and a FIFO output
/// buffer that never grows past `max_outputs`.
#[derive(Debug, Clone, PartialEq)]
pub struct StationRuntime {
    settings: StationSettings,
    jobs: Vec<StationJob>,
    outputs: Vec<(String, u32)>,
    next_id: u32,
    tick: u64,
}

impl StationRuntime {
    pub fn new(settings: StationSettings) -> Self {
        Self {
            settings,
            jobs: Vec::new(),
            outputs: Vec::new(),
            next_id: 0,
            tick: 0,
        }
    }

    pub fn settings(&self) -> &StationSettings { &self.settings }
    pub fn jobs(&self) -> &[StationJob] { &self.jobs }
    pub fn outputs(&self) -> &[(String, u32)] { &self.outputs }

    /// Append a job. Validation precedes insertion, so a rejected enqueue
    /// leaves the queue and tick byte for byte unchanged.
    pub fn enqueue(
        &mut self,
        recipe: String,
        duration: f64,
        output: String,
        count: u32,
    ) -> Result<u32> {
        if recipe.trim().is_empty() || output.trim().is_empty() || count == 0
            || !duration.is_finite() || duration <= 0.0
        {
            return Err(KeystoneError::invalid(
                "station needs a recipe, output, positive duration and count"));
        }
        if self.jobs.len() >= self.settings.max_jobs {
            return Err(KeystoneError::state("station job capacity reached"));
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)
            .ok_or_else(|| KeystoneError::state("station job id space exhausted"))?;
        self.jobs.push(StationJob {
            id,
            recipe,
            remaining: duration,
            output,
            count,
        });
        Ok(id)
    }

    /// Advance every outstanding job by `dt * speed`. Finished jobs are
    /// retired in id order and appended to the output buffer in the same
    /// order; the oldest outputs are dropped first when the buffer fills.
    pub fn step(&mut self, dt: f64) -> Result<Value> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(KeystoneError::invalid("station step needs a finite, positive dt"));
        }
        let mut order: Vec<usize> = (0..self.jobs.len()).collect();
        order.sort_by_key(|&index| self.jobs[index].id);
        let advanced = dt * self.settings.speed;
        let mut finished = Vec::new();
        for index in order {
            let job = &mut self.jobs[index];
            job.remaining -= advanced;
            if job.remaining <= 0.0 {
                finished.push(job.clone());
            }
        }
        if !finished.is_empty() {
            let ids: Vec<u32> = finished.iter().map(|job| job.id).collect();
            self.jobs.retain(|job| !ids.contains(&job.id));
            for job in finished {
                self.push_output(job.output, job.count);
            }
        }
        self.tick += 1;
        Ok(self.report())
    }

    fn push_output(&mut self, item: String, count: u32) {
        while self.outputs.len() >= self.settings.max_outputs {
            self.outputs.remove(0);
        }
        self.outputs.push((item, count));
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "tick": self.tick,
            "jobs": self.jobs.len(),
            "outputs": self.outputs.len(),
            "completed": self.outputs.iter().fold(0u32, |total, (_, count)| {
                total.saturating_add(*count)
            }),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "settings": self.settings.to_json(),
            "jobs": self.jobs.iter().map(StationJob::to_json).collect::<Vec<_>>(),
            "outputs": self.outputs.iter()
                .map(|(item, count)| json!({ "item": item, "count": count }))
                .collect::<Vec<_>>(),
            "tick": self.tick,
            "next_id": self.next_id,
        })
    }

    /// Restore a snapshot verbatim after validating its schema and contents.
    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("station snapshot needs a schema"))?;
        if schema != SCHEMA_VERSION as u64 {
            return Err(KeystoneError::invalid("unsupported station schema"));
        }
        let settings = StationSettings::from_json(
            value.get("settings")
                .ok_or_else(|| KeystoneError::invalid("station snapshot needs settings"))?,
        )?;
        let mut runtime = Self::new(settings);

        let jobs = value.get("jobs").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("station jobs must be an array"))?;
        runtime.jobs = jobs.iter().map(StationJob::from_json).collect::<Result<Vec<_>>>()?;
        if runtime.jobs.len() > runtime.settings.max_jobs {
            return Err(KeystoneError::invalid("station snapshot exceeds job capacity"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for job in &runtime.jobs {
            if !seen.insert(job.id) {
                return Err(KeystoneError::invalid("station job ids must be unique"));
            }
        }

        let outputs = value.get("outputs").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("station outputs must be an array"))?;
        for entry in outputs {
            let item = entry.get("item").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("station output entry needs an item"))?;
            let count = entry.get("count").and_then(Value::as_u64)
                .ok_or_else(|| KeystoneError::invalid("station output entry needs a count"))?;
            if item.trim().is_empty() || count == 0 || count > u32::MAX as u64 {
                return Err(KeystoneError::invalid("station output entry has invalid fields"));
            }
            if runtime.outputs.len() >= runtime.settings.max_outputs {
                return Err(KeystoneError::invalid("station snapshot exceeds output capacity"));
            }
            runtime.outputs.push((item.to_string(), count as u32));
        }

        runtime.tick = value.get("tick").and_then(Value::as_u64)
            .ok_or_else(|| KeystoneError::invalid("station snapshot needs a tick"))?;
        runtime.next_id = value.get("next_id").and_then(Value::as_u64)
            .and_then(|raw| u32::try_from(raw).ok())
            .ok_or_else(|| KeystoneError::invalid("station snapshot needs a valid next_id"))?;
        if runtime.jobs.iter().any(|job| job.id >= runtime.next_id) {
            return Err(KeystoneError::invalid("station snapshot has inconsistent job ids"));
        }
        Ok(runtime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reject_bad_speed() {
        assert!(StationSettings::new(0, 2.0, 64).is_err());
        assert!(StationSettings::new(16, 2.0, 0).is_err());
        assert!(StationSettings::new(16, 0.0, 64).is_err());
        assert!(StationSettings::new(16, -1.0, 64).is_err());
        assert!(StationSettings::new(16, f64::NAN, 64).is_err());
        assert!(StationSettings::new(16, f64::INFINITY, 64).is_err());
        let settings = StationSettings::new(16, 2.0, 64).unwrap();
        assert_eq!(settings.report()["max_jobs"], 16);
        assert_eq!(settings.report()["speed"], 2.0);
        assert_eq!(StationSettings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn job_completes() {
        let mut runtime = StationRuntime::new(StationSettings::new(4, 2.0, 8).unwrap());
        let id = runtime.enqueue("iron".to_string(), 1.0, "ingot".to_string(), 3).unwrap();
        assert_eq!(id, 0);
        assert_eq!(runtime.jobs()[0].remaining, 1.0);
        runtime.step(0.25).unwrap();
        assert_eq!(runtime.jobs()[0].remaining, 0.5);
        assert!(runtime.outputs().is_empty());
        runtime.step(0.25).unwrap();
        assert!(runtime.jobs().is_empty());
        assert_eq!(runtime.outputs(), &[("ingot".to_string(), 3)]);
        assert_eq!(runtime.report()["tick"], 2);
        assert_eq!(runtime.report()["completed"], 3);
        let replay = StationRuntime::from_json(&runtime.to_json()).unwrap();
        assert_eq!(replay, runtime);
        assert_eq!(replay.to_json(), runtime.to_json());
    }
}
