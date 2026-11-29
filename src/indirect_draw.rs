//! Serializable indirect draw settings and deterministic CPU command compaction.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Settings uploaded with the GPU-generated indirect arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndirectSettings {
    pub vertices_per_instance: u32,
    pub max_instances: u32,
}

impl IndirectSettings {
    pub fn new(vertices_per_instance: u32, max_instances: u32) -> Result<Self> {
        if vertices_per_instance == 0 || max_instances == 0 {
            return Err(KeystoneError::invalid("indirect draw needs positive limits"));
        }
        Ok(Self { vertices_per_instance, max_instances })
    }

    pub fn to_json(&self) -> Value {
        json!({"vertices_per_instance": self.vertices_per_instance,
            "max_instances": self.max_instances})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("vertices_per_instance").and_then(Value::as_u64).unwrap_or(0) as u32,
            value.get("max_instances").and_then(Value::as_u64).unwrap_or(0) as u32,
        )
    }

    pub fn report(&self) -> Value {
        json!({"vertices_per_instance": self.vertices_per_instance,
            "max_instances": self.max_instances})
    }
}

/// The four u32 values of a WebGPU draw_indirect command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawArgs {
    pub vertex_count: u32,
    pub instance_count: u32,
    pub first_vertex: u32,
    pub first_instance: u32,
}

impl DrawArgs {
    pub fn to_json(&self) -> Value {
        json!({"vertex_count": self.vertex_count, "instance_count": self.instance_count,
            "first_vertex": self.first_vertex, "first_instance": self.first_instance})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let read = |key: &str| value.get(key).and_then(Value::as_u64)
            .map(|number| number as u32)
            .ok_or_else(|| KeystoneError::invalid("draw args field is missing"));
        Ok(Self { vertex_count: read("vertex_count")?, instance_count: read("instance_count")?,
            first_vertex: read("first_vertex")?, first_instance: read("first_instance")? })
    }

    pub fn words(&self) -> [u32; 4] {
        [self.vertex_count, self.instance_count, self.first_vertex, self.first_instance]
    }

    pub fn report(&self) -> Value {
        json!({"vertex_count": self.vertex_count, "instance_count": self.instance_count})
    }
}

/// CPU reference of the command buffer the compute shader will generate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndirectPlan {
    pub args: DrawArgs,
    pub draw_list: Vec<u32>,
}

impl IndirectPlan {
    pub fn build(settings: &IndirectSettings, visibility: &[bool]) -> Result<Self> {
        if visibility.len() > settings.max_instances as usize {
            return Err(KeystoneError::invalid("visibility exceeds indirect instance capacity"));
        }
        let draw_list = visibility.iter().enumerate()
            .filter(|(_, visible)| **visible)
            .map(|(index, _)| index as u32)
            .collect::<Vec<_>>();
        Ok(Self {
            args: DrawArgs {
                vertex_count: settings.vertices_per_instance,
                instance_count: draw_list.len() as u32,
                first_vertex: 0,
                first_instance: 0,
            },
            draw_list,
        })
    }

    pub fn report(&self) -> Value {
        json!({"vertex_count": self.args.vertex_count,
            "instances": self.args.instance_count, "draw_list": self.draw_list})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_visibility_has_no_instances() {
        let plan = IndirectPlan::build(&IndirectSettings::new(6, 8).unwrap(), &[]).unwrap();
        assert_eq!(plan.args.instance_count, 0);
        assert!(plan.draw_list.is_empty());
    }
}
