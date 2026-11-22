//! Native windowed editor surface (feature `window`).
//!
//! The default build keeps a headless editor-state mirror so tooling and tests
//! stay deterministic. With `window`, `NativeWindow` creates a real OS window
//! via winit; the editor state is independent of the event loop.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

/// Window geometry and title.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self { title: "Keystone Editor".to_string(), width: 1280, height: 720, resizable: true }
    }
}

impl WindowConfig {
    pub fn new(title: &str, width: u32, height: u32) -> Result<Self> {
        if title.trim().is_empty() { return Err(KeystoneError::invalid("window title must be non-blank")); }
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("window size must be positive")); }
        Ok(Self { title: title.to_string(), width, height, resizable: true })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "title": self.title, "width": self.width,
            "height": self.height, "resizable": self.resizable,
        })
    }
}

/// Named editor panel visible in the windowed surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorPanel {
    Scene,
    Viewport,
    Inspector,
    Console,
}

impl EditorPanel {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Scene => "scene", Self::Viewport => "viewport", Self::Inspector => "inspector", Self::Console => "console" }
    }
}

/// Headless mirror of the editor surface state.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorSurface {
    config: WindowConfig,
    panels: Vec<EditorPanel>,
    selection: Vec<String>,
    frames: u64,
}

impl Default for EditorSurface {
    fn default() -> Self {
        Self {
            config: WindowConfig::default(),
            panels: vec![EditorPanel::Scene, EditorPanel::Viewport, EditorPanel::Inspector, EditorPanel::Console],
            selection: Vec::new(),
            frames: 0,
        }
    }
}

impl EditorSurface {
    pub fn new(config: WindowConfig) -> Self { Self { config, ..Self::default() } }

    pub fn config(&self) -> &WindowConfig { &self.config }
    pub fn panels(&self) -> &[EditorPanel] { &self.panels }
    pub fn selection(&self) -> &[String] { &self.selection }
    pub fn frames(&self) -> u64 { self.frames }

    pub fn select(&mut self, ids: Vec<String>) { self.selection = ids; }

    pub fn toggle_panel(&mut self, panel: EditorPanel) -> bool {
        if let Some(index) = self.panels.iter().position(|item| *item == panel) {
            self.panels.remove(index);
            false
        } else {
            self.panels.push(panel);
            true
        }
    }

    /// Advance one editor frame (called by the window event loop).
    pub fn tick(&mut self) { self.frames += 1; }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "window": self.config.to_json(),
            "panels": self.panels.iter().map(|panel| panel.as_str()).collect::<Vec<_>>(),
            "selection": self.selection,
            "frames": self.frames,
        })
    }
}

/// A real OS window backed by winit (feature `window`).
#[cfg(feature = "window")]
pub struct NativeWindow {
    _event_loop: winit::event_loop::EventLoop<()>,
    window: winit::window::Window,
}

#[cfg(feature = "window")]
impl NativeWindow {
    /// Open a native window, or `None` when no display is available.
    #[allow(deprecated)]
    pub fn new(config: &WindowConfig) -> Option<Self> {
        use winit::dpi::PhysicalSize;
        #[cfg(target_os = "windows")]
        use winit::platform::windows::EventLoopBuilderExtWindows;

        let mut builder = winit::event_loop::EventLoopBuilder::new();
        #[cfg(target_os = "windows")]
        builder.with_any_thread(true);
        let event_loop = builder.build().ok()?;
        let attributes = winit::window::Window::default_attributes()
            .with_title(&config.title)
            .with_inner_size(PhysicalSize::new(config.width, config.height))
            .with_resizable(config.resizable);
        let window = event_loop.create_window(attributes).ok()?;
        Some(Self { _event_loop: event_loop, window })
    }

    pub fn title(&self) -> String { self.window.title() }
    pub fn id(&self) -> String { format!("{:?}", self.window.id()) }
    pub fn request_redraw(&self) { self.window.request_redraw(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_surface_tracks_panels_selection_and_frames() {
        let mut surface = EditorSurface::new(WindowConfig::new("Test", 800, 600).unwrap());
        assert_eq!(surface.panels().len(), 4);
        assert!(!surface.toggle_panel(EditorPanel::Console));
        assert_eq!(surface.panels().len(), 3);
        assert!(surface.toggle_panel(EditorPanel::Console));
        surface.select(vec!["cube-1".to_string()]);
        surface.tick();
        surface.tick();
        let report = surface.report();
        assert_eq!(report["frames"], 2);
        assert_eq!(report["selection"][0], "cube-1");
        assert_eq!(report["window"]["width"], 800);
    }

    #[test]
    fn window_config_validates_inputs() {
        assert!(WindowConfig::new("", 100, 100).is_err());
        assert!(WindowConfig::new("ok", 0, 100).is_err());
        assert_eq!(WindowConfig::default().to_json()["title"], "Keystone Editor");
    }

    #[cfg(feature = "window")]
    #[test]
    fn native_window_opens_when_display_exists() {
        let config = WindowConfig::new("Keystone Test", 320, 240).unwrap();
        let Some(window) = NativeWindow::new(&config) else {
            println!("no display available; skipping native window check");
            return;
        };
        assert_eq!(window.title(), "Keystone Test".to_string());
        window.request_redraw();
    }
}
