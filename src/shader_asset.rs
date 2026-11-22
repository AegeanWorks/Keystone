//! Shader asset tooling: load WGSL modules from disk and validate them with
//! naga. Available behind the `shader` feature; the default engine build has
//! no shader-compiler dependency.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A loaded WGSL source module.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderAsset {
    pub name: String,
    pub path: PathBuf,
    pub source: String,
}

impl ShaderAsset {
    pub fn new(name: impl Into<String>, path: impl AsRef<Path>, source: impl Into<String>) -> Result<Self> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("shader name must be non-blank"));
        }
        let source = source.into();
        if source.trim().is_empty() {
            return Err(KeystoneError::invalid("shader source must be non-blank"));
        }
        Ok(Self { name, path: path.as_ref().to_path_buf(), source })
    }

    /// Parse and validate this module with naga.
    #[cfg(feature = "shader")]
    pub fn validate(&self) -> Result<ShaderValidation> {
        let module = naga::front::wgsl::parse_str(&self.source)
            .map_err(|error| KeystoneError::invalid(format!(
                "WGSL parse error in {}: {}", self.name, error.emit_to_string(&self.source)
            )))?;
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        let _info = validator.validate(&module)
            .map_err(|error| KeystoneError::invalid(format!(
                "WGSL validation error in {}: {}", self.name, error
            )))?;
        Ok(ShaderValidation {
            name: self.name.clone(),
            functions: module.functions.len(),
            entry_points: module.entry_points.len(),
            types: module.types.len(),
            bindings: module.global_variables.len(),
        })
    }

    #[cfg(not(feature = "shader"))]
    pub fn validate(&self) -> Result<ShaderValidation> {
        Ok(ShaderValidation {
            name: self.name.clone(), functions: 0, entry_points: 0, types: 0, bindings: 0,
        })
    }
}

/// Result of validating one shader module.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderValidation {
    pub name: String,
    pub functions: usize,
    pub entry_points: usize,
    pub types: usize,
    pub bindings: usize,
}

impl ShaderValidation {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name, "functions": self.functions,
            "entry_points": self.entry_points, "types": self.types, "bindings": self.bindings,
        })
    }
}

/// A library of named shader modules loaded from disk or embedded.
#[derive(Debug, Clone, Default)]
pub struct ShaderLibrary {
    shaders: BTreeMap<String, ShaderAsset>,
}

impl ShaderLibrary {
    pub fn new() -> Self { Self::default() }

    pub fn insert(&mut self, shader: ShaderAsset) -> Result<()> {
        if self.shaders.contains_key(&shader.name) {
            return Err(KeystoneError::invalid(format!("duplicate shader: {}", shader.name)));
        }
        self.shaders.insert(shader.name.clone(), shader);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&ShaderAsset> { self.shaders.get(name) }
    pub fn len(&self) -> usize { self.shaders.len() }
    pub fn is_empty(&self) -> bool { self.shaders.is_empty() }
    pub fn names(&self) -> Vec<&str> { self.shaders.keys().map(String::as_str).collect() }

    /// Load every `.wgsl` file in a directory, naming modules after the file stem.
    pub fn load_dir(&mut self, directory: impl AsRef<Path>) -> Result<usize> {
        let directory = directory.as_ref();
        if !directory.is_dir() {
            return Err(KeystoneError::invalid(format!("shader directory not found: {}", directory.display())));
        }
        let mut loaded = 0;
        let mut paths: Vec<PathBuf> = std::fs::read_dir(directory)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("wgsl"))
            .collect();
        paths.sort();
        for path in paths {
            let name = path.file_stem().and_then(|stem| stem.to_str())
                .ok_or_else(|| KeystoneError::invalid("shader file needs a name"))?;
            let source = std::fs::read_to_string(&path)?;
            self.insert(ShaderAsset::new(name, &path, source)?)?;
            loaded += 1;
        }
        Ok(loaded)
    }

    /// Validate every module, returning one report per shader in name order.
    pub fn validate_all(&self) -> Result<Vec<ShaderValidation>> {
        self.shaders.values().map(ShaderAsset::validate).collect()
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "shaders": self.shaders.values().map(|shader| json!({
                "name": shader.name, "path": shader.path.to_string_lossy(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Built-in WGSL modules used by the GPU renderer.
pub fn builtin_library() -> ShaderLibrary {
    let mut library = ShaderLibrary::new();
    let shaders = [
        ("triangle", include_str!("../assets/shaders/triangle.wgsl")),
        ("scene", include_str!("../assets/shaders/scene.wgsl")),
        ("shadow", include_str!("../assets/shaders/shadow.wgsl")),
        ("pbr", include_str!("../assets/shaders/pbr.wgsl")),
        ("skinned", include_str!("../assets/shaders/skinned.wgsl")),
        ("pbr_textured", include_str!("../assets/shaders/pbr_textured.wgsl")),
        ("instanced", include_str!("../assets/shaders/instanced.wgsl")),
    ];
    for (name, source) in shaders {
        let _ = library.insert(ShaderAsset::new(name, format!("assets/shaders/{name}.wgsl"), source).unwrap());
    }
    library
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r"
@vertex fn vs_main() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }
@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }
";

    #[test]
    fn builtin_shaders_are_valid() {
        let library = builtin_library();
        assert_eq!(library.len(), 7);
        let reports = library.validate_all().unwrap();
        assert_eq!(reports.len(), 7);
        #[cfg(feature = "shader")] {
            assert!(reports.iter().all(|report| report.entry_points >= 1));
            assert_eq!(reports.iter().find(|report| report.name == "shadow").unwrap().entry_points, 1);
            assert_eq!(reports.iter().find(|report| report.name == "scene").unwrap().entry_points, 2);
        }
        assert_eq!(library.report()["shaders"].as_array().unwrap().len(), 7);
    }

    #[cfg(feature = "shader")]
    #[test]
    fn invalid_wgsl_is_rejected() {
        let shader = ShaderAsset::new("bad", "bad.wgsl", "@vertex fn broken( {").unwrap();
        assert!(shader.validate().is_err(), "malformed WGSL must not validate");
    }

    #[test]
    fn load_dir_reads_wgsl_files() {
        let dir = std::env::temp_dir().join(format!("keystone_shaders_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.wgsl"), VALID).unwrap();
        std::fs::write(dir.join("b.wgsl"), VALID).unwrap();
        std::fs::write(dir.join("ignored.txt"), "not a shader").unwrap();

        let mut library = ShaderLibrary::new();
        assert_eq!(library.load_dir(&dir).unwrap(), 2);
        assert_eq!(library.names(), vec!["a", "b"]);
        #[cfg(feature = "shader")]
        assert!(library.validate_all().unwrap().iter().all(|report| report.entry_points == 2));
        assert!(library.insert(ShaderAsset::new("a", "x", VALID).unwrap()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
