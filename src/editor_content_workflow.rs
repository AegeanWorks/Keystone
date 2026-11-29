//! Serializable content documents with variants and multi-document history.

use crate::editor_widgets::{asset_cards, AssetCard, WidgetFrame};
use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn set_path(current: &mut Value, segments: &[&str], value: Value) -> Result<()> {
    if segments.is_empty() {
        *current = value;
        return Ok(());
    }
    let segment = segments[0];
    match current {
        Value::Object(entries) => {
            let child = entries.get_mut(segment)
                .ok_or_else(|| KeystoneError::invalid(format!("variant path key not found: {segment}")))?;
            set_path(child, &segments[1..], value)
        },
        Value::Array(items) => {
            let index = items.iter()
                .position(|item| item.get("id").and_then(Value::as_str) == Some(segment))
                .ok_or_else(|| KeystoneError::invalid(format!("variant path node not found: {segment}")))?;
            set_path(&mut items[index], &segments[1..], value)
        },
        _ => Err(KeystoneError::invalid("variant path crosses a scalar value")),
    }
}

fn apply_overrides(document: &mut Value, overrides: &BTreeMap<String, Value>) -> Result<()> {
    for (path, value) in overrides {
        let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        if segments.is_empty() {
            return Err(KeystoneError::invalid("variant path must not be empty"));
        }
        set_path(document, &segments, value.clone())?;
    }
    Ok(())
}

/// A named, deterministic patch over a base prefab or scene document.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentVariant {
    pub name: String,
    pub description: String,
    pub overrides: BTreeMap<String, Value>,
}

impl DocumentVariant {
    pub fn new(name: &str, overrides: BTreeMap<String, Value>) -> Result<Self> {
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("variant needs a name"));
        }
        if overrides.keys().any(|key| key.trim().is_empty()) {
            return Err(KeystoneError::invalid("variant paths must be non-blank"));
        }
        Ok(Self { name: name.to_string(), description: String::new(), overrides })
    }

    pub fn with_description(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    pub fn report(&self) -> Value {
        json!({"name": self.name, "description": self.description,
            "overrides": self.overrides})
    }
}

/// One serialized prefab/scene document with selectable variants.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentDocument {
    pub id: String,
    pub kind: String,
    base: Value,
    variants: BTreeMap<String, DocumentVariant>,
    active_variant: Option<String>,
    revision: u64,
}

impl ContentDocument {
    pub fn new(id: &str, kind: &str, base: Value) -> Result<Self> {
        if id.trim().is_empty() || kind.trim().is_empty() {
            return Err(KeystoneError::invalid("content document needs an id and kind"));
        }
        if !base.is_object() {
            return Err(KeystoneError::invalid("content document must be a JSON object"));
        }
        Ok(Self {
            id: id.to_string(), kind: kind.to_string(), base,
            variants: BTreeMap::new(), active_variant: None, revision: 0,
        })
    }

    pub fn variants(&self) -> &BTreeMap<String, DocumentVariant> { &self.variants }

    pub fn active_variant(&self) -> Option<&str> { self.active_variant.as_deref() }

    pub fn add_variant(&mut self, variant: DocumentVariant) -> Result<()> {
        if self.variants.contains_key(&variant.name) {
            return Err(KeystoneError::invalid("variant name already exists"));
        }
        let mut resolved = self.base.clone();
        apply_overrides(&mut resolved, &variant.overrides)?;
        self.variants.insert(variant.name.clone(), variant);
        self.revision += 1;
        Ok(())
    }

    pub fn set_active_variant(&mut self, name: Option<&str>) -> Result<()> {
        if let Some(name) = name {
            if !self.variants.contains_key(name) {
                return Err(KeystoneError::invalid("active variant does not exist"));
            }
        }
        self.active_variant = name.map(str::to_string);
        self.revision += 1;
        Ok(())
    }

    pub fn resolve_base(&self) -> Result<Value> { Ok(self.base.clone()) }

    pub fn resolve(&self) -> Result<Value> {
        let mut resolved = self.base.clone();
        if let Some(name) = &self.active_variant {
            let variant = self.variants.get(name)
                .ok_or_else(|| KeystoneError::invalid("active variant does not exist"))?;
            apply_overrides(&mut resolved, &variant.overrides)?;
        }
        Ok(resolved)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "id": self.id, "kind": self.kind, "base": self.base,
            "variants": self.variants.values().map(|variant| variant.report()).collect::<Vec<_>>(),
            "active_variant": self.active_variant, "revision": self.revision,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let id = value.get("id").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("content document needs an id"))?;
        let kind = value.get("kind").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("content document needs a kind"))?;
        let base = value.get("base").cloned()
            .ok_or_else(|| KeystoneError::invalid("content document needs a base"))?;
        let mut document = Self::new(id, kind, base)?;
        if let Some(variants) = value.get("variants").and_then(Value::as_array) {
            for entry in variants {
                let name = entry.get("name").and_then(Value::as_str)
                    .ok_or_else(|| KeystoneError::invalid("variant needs a name"))?;
                let mut overrides = BTreeMap::new();
                if let Some(object) = entry.get("overrides").and_then(Value::as_object) {
                    for (path, patch) in object { overrides.insert(path.clone(), patch.clone()); }
                }
                let mut variant = DocumentVariant::new(name, overrides)?;
                if let Some(description) = entry.get("description").and_then(Value::as_str) {
                    variant = variant.with_description(description);
                }
                document.add_variant(variant)?;
            }
        }
        if let Some(active) = value.get("active_variant").and_then(Value::as_str) {
            document.set_active_variant(Some(active))?;
        }
        if let Some(revision) = value.get("revision").and_then(Value::as_u64) {
            document.revision = revision;
        }
        Ok(document)
    }

    pub fn report(&self) -> Value {
        json!({
            "id": self.id, "kind": self.kind, "revision": self.revision,
            "variants": self.variants.keys().collect::<Vec<_>>(),
            "active_variant": self.active_variant,
        })
    }
}

type Snapshot = BTreeMap<String, ContentDocument>;

/// Multi-document editor workspace with a single reversible history.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentDocumentWorkspace {
    documents: Snapshot,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl Default for ContentDocumentWorkspace {
    fn default() -> Self { Self { documents: BTreeMap::new(), undo: Vec::new(), redo: Vec::new() } }
}

impl ContentDocumentWorkspace {
    pub fn new() -> Self { Self::default() }

    fn record(&mut self) {
        self.undo.push(self.documents.clone());
        self.redo.clear();
    }

    pub fn open(&mut self, document: ContentDocument) -> Result<()> {
        if self.documents.contains_key(&document.id) {
            return Err(KeystoneError::invalid("content document already open"));
        }
        self.documents.insert(document.id.clone(), document);
        Ok(())
    }

    pub fn document(&self, id: &str) -> Option<&ContentDocument> { self.documents.get(id) }

    /// Apply a reversible edit to one open document.
    pub fn edit<F>(&mut self, id: &str, edit: F) -> Result<()>
    where F: FnOnce(&mut ContentDocument) -> Result<()> {
        self.record();
        let Some(document) = self.documents.get_mut(id) else {
            self.undo.pop();
            return Err(KeystoneError::invalid("content document is not open"));
        };
        if edit(document).is_err() {
            if let Some(previous) = self.undo.pop() { self.documents = previous; }
            self.redo.clear();
            return Err(KeystoneError::invalid("content document edit failed"));
        }
        Ok(())
    }

    pub fn undo(&mut self) -> Result<()> {
        let previous = self.undo.pop().ok_or_else(|| KeystoneError::invalid("no content undo"))?;
        self.redo.push(self.documents.clone());
        self.documents = previous;
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or_else(|| KeystoneError::invalid("no content redo"))?;
        self.undo.push(self.documents.clone());
        self.documents = next;
        Ok(())
    }

    pub fn refresh_browser(&self, width: usize, height: usize) -> Result<Vec<AssetCard>> {
        let entries = self.documents.values()
            .map(|document| (document.id.clone(), document.kind.clone()))
            .collect::<Vec<_>>();
        asset_cards(&entries, width, height)
    }

    pub fn apply_to_browser(
        &self, frame: &mut WidgetFrame, width: usize, height: usize,
    ) -> Result<()> {
        frame.cards = self.refresh_browser(width, height)?;
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "documents": self.documents.values().map(|document| document.to_json()).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let entries = value.get("documents").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("workspace documents must be an array"))?;
        let mut workspace = Self::new();
        for entry in entries {
            workspace.open(ContentDocument::from_json(entry)?)?;
        }
        Ok(workspace)
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1, "documents": self.documents.len(),
            "document_ids": self.documents.keys().collect::<Vec<_>>(),
            "variants": self.documents.values().map(|document| document.variants.len()).sum::<usize>(),
            "undo_depth": self.undo.len(), "redo_depth": self.redo.len(),
            "documents_by_id": self.documents.values().map(|document| document.report()).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_workspace_has_no_documents() {
        assert_eq!(ContentDocumentWorkspace::new().report()["documents"], 0);
    }

    #[test]
    fn variant_patch_requires_a_node_path() {
        let mut overrides = BTreeMap::new();
        overrides.insert("missing".to_string(), json!(true));
        let variant = DocumentVariant::new("bad", overrides).unwrap();
        let mut document = ContentDocument::new("a", "prefab", json!({"roots": []})).unwrap();
        assert!(document.add_variant(variant).is_err());
    }
}
