//! Deterministic dock layouts and keybinding command dispatch for the editor.

use crate::error::{KeystoneError, Result};
use crate::gui_widgets::{GuiFrame, GuiKind, GuiWidget};
use crate::window_surface::EditorPanel;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Edge of the editor window a panel is docked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DockPosition {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

impl DockPosition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Left => "left", Self::Right => "right", Self::Top => "top",
            Self::Bottom => "bottom", Self::Center => "center",
        }
    }

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "left" => Ok(Self::Left), "right" => Ok(Self::Right), "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom), "center" => Ok(Self::Center),
            other => Err(KeystoneError::invalid(format!("unknown dock position: {other}"))),
        }
    }
}

/// One dockable panel with a stable edge and extent.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelDock {
    pub panel: EditorPanel,
    pub dock: DockPosition,
    pub size: f64,
    pub visible: bool,
}

impl PanelDock {
    pub fn new(panel: EditorPanel, dock: DockPosition, size: f64) -> Result<Self> {
        if !size.is_finite() || size <= 0.0 {
            return Err(KeystoneError::invalid("dock size must be positive and finite"));
        }
        Ok(Self { panel, dock, size, visible: true })
    }

    pub fn report(&self) -> Value {
        json!({"panel": self.panel.as_str(), "dock": self.dock.as_str(),
            "size": self.size, "visible": self.visible})
    }
}

/// Serializable editor layout with deterministic panel ordering.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceLayout {
    pub name: String,
    pub panels: Vec<PanelDock>,
    active: Option<EditorPanel>,
}

impl WorkspaceLayout {
    pub fn new(name: &str) -> Result<Self> {
        if name.trim().is_empty() {
            return Err(KeystoneError::invalid("workspace layout needs a name"));
        }
        Ok(Self {
            name: name.to_string(),
            panels: vec![
                PanelDock::new(EditorPanel::Scene, DockPosition::Left, 260.0)?,
                PanelDock::new(EditorPanel::Viewport, DockPosition::Center, 1.0)?,
                PanelDock::new(EditorPanel::Inspector, DockPosition::Right, 280.0)?,
                PanelDock::new(EditorPanel::Console, DockPosition::Bottom, 180.0)?,
            ],
            active: Some(EditorPanel::Viewport),
        })
    }

    fn entry(&mut self, panel: EditorPanel) -> Result<&mut PanelDock> {
        self.panels.iter_mut().find(|entry| entry.panel == panel)
            .ok_or_else(|| KeystoneError::invalid("panel is not in this layout"))
    }

    pub fn dock(&mut self, panel: EditorPanel, dock: DockPosition, size: f64) -> Result<()> {
        let entry = self.entry(panel)?;
        let updated = PanelDock::new(panel, dock, size)?;
        *entry = PanelDock { visible: entry.visible, ..updated };
        Ok(())
    }

    pub fn set_visible(&mut self, panel: EditorPanel, visible: bool) -> Result<()> {
        self.entry(panel)?.visible = visible;
        Ok(())
    }

    pub fn activate(&mut self, panel: EditorPanel) -> Result<()> {
        if !self.panels.iter().any(|entry| entry.panel == panel) {
            return Err(KeystoneError::invalid("panel is not in this layout"));
        }
        self.active = Some(panel);
        Ok(())
    }

    pub fn active(&self) -> Option<EditorPanel> { self.active }

    /// Convert the layout into bounded retained-mode widgets.
    pub fn to_gui_frame(&self, width: f64, height: f64) -> Result<GuiFrame> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(KeystoneError::invalid("workspace dimensions must be positive"));
        }
        let mut widgets = Vec::new();
        let mut per_dock: BTreeMap<DockPosition, usize> = BTreeMap::new();
        for entry in &self.panels {
            if !entry.visible { continue; }
            let slot = per_dock.entry(entry.dock).or_insert(0);
            let offset = *slot as f64 * 24.0;
            *slot += 1;
            let rect = match entry.dock {
                DockPosition::Left => {
                    let w = entry.size.min(width * 0.6);
                    [0.0, offset, w, (height - offset).max(0.0)]
                },
                DockPosition::Right => {
                    let w = entry.size.min(width * 0.4);
                    [(width - w).max(0.0), offset, w, (height - offset).max(0.0)]
                },
                DockPosition::Top => {
                    let h = entry.size.min(height * 0.4);
                    [offset, 0.0, (width - offset).max(0.0), h]
                },
                DockPosition::Bottom => {
                    let h = entry.size.min(height * 0.4);
                    [offset, (height - h).max(0.0), (width - offset).max(0.0), h]
                },
                DockPosition::Center => {
                    [width * 0.25, height * 0.15, width * 0.5, height * 0.7]
                },
            };
            let color = if self.active == Some(entry.panel) { [210, 170, 70] }
                else { [45, 55, 75] };
            let index = widgets.len();
            widgets.push(GuiWidget {
                index, kind: GuiKind::Panel, label: entry.panel.as_str().to_string(),
                value: entry.dock.as_str().to_string(), rect, color,
            });
        }
        Ok(GuiFrame { widgets })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1, "name": self.name,
            "active": self.active.map(|panel| panel.as_str()),
            "panels": self.panels.iter().map(|entry| entry.report()).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("workspace layout needs a name"))?;
        let mut layout = Self::new(name)?;
        let panels = value.get("panels").and_then(Value::as_array)
            .ok_or_else(|| KeystoneError::invalid("workspace panels must be an array"))?;
        layout.panels.clear();
        for entry in panels {
            let panel = EditorPanel::from_str(entry.get("panel").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("dock panel is required"))?)?;
            let dock = DockPosition::from_str(entry.get("dock").and_then(Value::as_str)
                .ok_or_else(|| KeystoneError::invalid("dock position is required"))?)?;
            let size = entry.get("size").and_then(Value::as_f64)
                .ok_or_else(|| KeystoneError::invalid("dock size is required"))?;
            let mut dock_entry = PanelDock::new(panel, dock, size)?;
            dock_entry.visible = entry.get("visible").and_then(Value::as_bool).unwrap_or(true);
            layout.panels.push(dock_entry);
        }
        if let Some(active) = value.get("active").and_then(Value::as_str) {
            layout.activate(EditorPanel::from_str(active)?)?;
        }
        Ok(layout)
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "panels": self.panels.len(),
            "visible": self.panels.iter().filter(|entry| entry.visible).count(),
            "active": self.active.map(|panel| panel.as_str()),
            "docks": self.panels.iter().map(|entry| entry.dock.as_str()).collect::<Vec<_>>(),
        })
    }
}

fn normalize_key(key: &str) -> String {
    let mut parts: Vec<String> = key.split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty()).collect();
    parts.sort();
    parts.join("+")
}

/// Normalized key-to-command bindings with a deterministic dispatch history.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandDispatcher {
    bindings: BTreeMap<String, String>,
    history: Vec<String>,
}

impl Default for CommandDispatcher {
    fn default() -> Self {
        let mut bindings = BTreeMap::new();
        bindings.insert(normalize_key("ctrl+s"), "file.save".to_string());
        bindings.insert(normalize_key("ctrl+z"), "edit.undo".to_string());
        bindings.insert(normalize_key("ctrl+shift+z"), "edit.redo".to_string());
        bindings.insert(normalize_key("f1"), "view.viewport".to_string());
        bindings.insert(normalize_key("tab"), "panel.next".to_string());
        Self { bindings, history: Vec::new() }
    }
}

impl CommandDispatcher {
    pub fn new() -> Self { Self::default() }

    pub fn bind(&mut self, key: &str, command: &str) -> Result<()> {
        let key = normalize_key(key);
        if key.is_empty() || command.trim().is_empty() {
            return Err(KeystoneError::invalid("binding needs a key and command"));
        }
        self.bindings.insert(key, command.to_string());
        Ok(())
    }

    pub fn dispatch(&mut self, key: &str) -> Result<String> {
        let command = self.bindings.get(&normalize_key(key))
            .ok_or_else(|| KeystoneError::invalid("no command bound to key"))?
            .clone();
        self.history.push(command.clone());
        Ok(command)
    }

    pub fn report(&self) -> Value {
        json!({
            "bindings": self.bindings.len(), "history": self.history,
            "keys": self.bindings.keys().collect::<Vec<_>>(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "bindings": self.bindings, "history": self.history})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let mut dispatcher = Self::new();
        dispatcher.bindings.clear();
        if let Some(bindings) = value.get("bindings").and_then(Value::as_object) {
            for (key, command) in bindings {
                let command = command.as_str()
                    .ok_or_else(|| KeystoneError::invalid("command must be text"))?;
                dispatcher.bindings.insert(key.clone(), command.to_string());
            }
        }
        if let Some(history) = value.get("history").and_then(Value::as_array) {
            for entry in history {
                dispatcher.history.push(entry.as_str()
                    .ok_or_else(|| KeystoneError::invalid("history entry must be text"))?.to_string());
            }
        }
        Ok(dispatcher)
    }
}

/// Editor workspace pairing a layout with its keybinding dispatcher.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorWorkspace {
    name: String,
    layout: WorkspaceLayout,
    commands: CommandDispatcher,
}

impl EditorWorkspace {
    pub fn new(name: &str) -> Result<Self> {
        Ok(Self { name: name.to_string(), layout: WorkspaceLayout::new(name)?,
            commands: CommandDispatcher::new() })
    }

    pub fn layout(&self) -> &WorkspaceLayout { &self.layout }
    pub fn layout_mut(&mut self) -> &mut WorkspaceLayout { &mut self.layout }
    pub fn commands(&self) -> &CommandDispatcher { &self.commands }

    pub fn dispatch_key(&mut self, key: &str) -> Result<String> { self.commands.dispatch(key) }

    pub fn to_gui_frame(&self, width: f64, height: f64) -> Result<GuiFrame> {
        self.layout.to_gui_frame(width, height)
    }

    pub fn to_json(&self) -> Value {
        json!({"schema": 1, "name": self.name, "layout": self.layout.to_json(),
            "commands": self.commands.to_json()})
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("workspace needs a name"))?;
        Ok(Self {
            name: name.to_string(),
            layout: WorkspaceLayout::from_json(
                value.get("layout").ok_or_else(|| KeystoneError::invalid("workspace layout is required"))?)?,
            commands: CommandDispatcher::from_json(
                value.get("commands").ok_or_else(|| KeystoneError::invalid("workspace commands are required"))?)?,
        })
    }

    pub fn report(&self) -> Value {
        json!({"name": self.name, "layout": self.layout.report(),
            "commands": self.commands.report()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_normalization_is_stable() {
        assert_eq!(normalize_key("Ctrl + Shift + Z"), normalize_key("shift+ctrl+z"));
    }

    #[test]
    fn default_workspace_has_four_panels() {
        assert_eq!(EditorWorkspace::new("default").unwrap().report()["layout"]["panels"], 4);
    }
}
