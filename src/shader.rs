//! Shader source declarations with deterministic validation.
//! Port of `keystone/gpu/shader.py`.

use crate::error::{KeystoneError, Result};
use crate::math3d::{Mat4, Vec3};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A named shader pair with a declared uniform layout.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderProgram {
    pub name: String,
    pub vertex: String,
    pub fragment: String,
    pub uniforms: BTreeMap<String, String>,
    values: BTreeMap<String, UniformValue>,
}

impl ShaderProgram {
    pub fn new(name: &str, vertex: &str, fragment: &str) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("shader name must be non-blank")); }
        if vertex.trim().is_empty() || fragment.trim().is_empty() {
            return Err(KeystoneError::invalid("shader sources must be non-empty"));
        }
        Ok(Self {
            name: name.to_string(), vertex: vertex.to_string(), fragment: fragment.to_string(),
            uniforms: BTreeMap::new(), values: BTreeMap::new(),
        })
    }

    pub fn declare(&mut self, name: &str, kind: &str) -> Result<()> {
        if !matches!(kind, "float" | "vec2" | "vec3" | "vec4" | "mat4" | "int") {
            return Err(KeystoneError::invalid(format!("unknown uniform type {kind:?}")));
        }
        self.uniforms.insert(name.to_string(), kind.to_string());
        Ok(())
    }

    /// Store a mat4 upload as its 16 column-major floats, matching
    /// `glUniformMatrix4fv` with `transpose = false`.
    pub fn set_mat4(&mut self, name: &str, matrix: Mat4) {
        self.values.insert(name.to_string(), UniformValue::Floats(matrix.flat().to_vec()));
    }

    /// Store a mat4 array as a flat float stream with the `[0]` lookup rule.
    pub fn set_mat4_array(&mut self, name: &str, matrices: &[Mat4]) {
        let mut flat = Vec::new();
        for matrix in matrices { flat.extend_from_slice(&matrix.flat()); }
        self.values.insert(format!("{name}[0]"), UniformValue::Floats(flat));
    }

    pub fn set_vec3(&mut self, name: &str, vector: Vec3) {
        self.values.insert(name.to_string(), UniformValue::Floats(vector.as_array().to_vec()));
    }

    pub fn set_vec3_array(&mut self, name: &str, vectors: &[Vec3]) {
        let mut flat = Vec::new();
        for vector in vectors { flat.extend_from_slice(&vector.as_array()); }
        self.values.insert(format!("{name}[0]"), UniformValue::Floats(flat));
    }

    pub fn set_float(&mut self, name: &str, value: f64) {
        self.values.insert(name.to_string(), UniformValue::Floats(vec![value]));
    }

    pub fn set_float_array(&mut self, name: &str, values: &[f64]) {
        self.values.insert(format!("{name}[0]"), UniformValue::Floats(values.to_vec()));
    }

    pub fn set_int(&mut self, name: &str, value: i64) {
        self.values.insert(name.to_string(), UniformValue::Ints(vec![value]));
    }

    pub fn uniform_floats(&self, name: &str) -> Option<&[f64]> {
        match self.values.get(name) { Some(UniformValue::Floats(values)) => Some(values), _ => None }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "vertex_bytes": self.vertex.len(),
            "fragment_bytes": self.fragment.len(),
            "uniforms": self.uniforms,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
enum UniformValue {
    Floats(Vec<f64>),
    Ints(Vec<i64>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_uniforms_and_rejects_bad_types() {
        let mut shader = ShaderProgram::new("pbr", "#version 330\nvoid main(){}", "#version 330\nvoid main(){}").unwrap();
        shader.declare("uModel", "mat4").unwrap();
        shader.declare("uColor", "vec3").unwrap();
        assert_eq!(shader.to_json()["uniforms"]["uModel"], "mat4");
        assert!(shader.declare("bad", "bool").is_err());
        assert!(ShaderProgram::new("", "v", "f").is_err());

        shader.set_mat4("uModel", Mat4::translation(1.0, 2.0, 3.0));
        assert_eq!(shader.uniform_floats("uModel").unwrap().len(), 16);
        assert_eq!(shader.uniform_floats("uModel").unwrap()[12..15], [1.0, 2.0, 3.0]);
        shader.set_vec3_array("uBones", &[Vec3::new(1.0, 2.0, 3.0), Vec3::RIGHT]);
        assert_eq!(shader.uniform_floats("uBones[0]").unwrap(),
                   &[1.0, 2.0, 3.0, 1.0, 0.0, 0.0]);
    }
}
