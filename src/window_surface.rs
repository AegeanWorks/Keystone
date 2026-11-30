//! Native windowed editor surface (feature `window`).
//!
//! The default build keeps a headless editor-state mirror so tooling and tests
//! stay deterministic. With `window`, `NativeWindow` creates a real OS window
//! via winit; the editor state is independent of the event loop.

use crate::error::{KeystoneError, Result};
pub use crate::editor_interaction::PointerButton;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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

    pub fn from_str(value: &str) -> Result<Self> {
        match value {
            "scene" => Ok(Self::Scene), "viewport" => Ok(Self::Viewport),
            "inspector" => Ok(Self::Inspector), "console" => Ok(Self::Console),
            other => Err(KeystoneError::invalid(format!("unknown editor panel: {other}"))),
        }
    }
}

/// Headless mirror of the editor surface state.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorSurface {
    config: WindowConfig,
    panels: Vec<EditorPanel>,
    selection: Vec<String>,
    frames: u64,
    viewport: crate::editor_authoring::ViewportCamera,
    gizmo_mode: crate::editor_authoring::GizmoMode,
    hovered_gizmo: Option<usize>,
    selected_transform: crate::scene::Transform,
    pub widgets: crate::editor_widgets::WidgetFrame,
    pub graph: crate::node_graph_editor::NodeGraph,
    pub property_rows: Vec<crate::node_graph_editor::PropertyRow>,
    pub interaction: crate::editor_interaction::EditorInteraction,
    pub gui: crate::gui_widgets::GuiFrame,
    /// Editable visual-script graph shown as widgets on the editor surface.
    pub script_editor: crate::visual_script::VisualScriptEditor,
    pub script_gui: crate::gui_widgets::GuiFrame,
    /// Editable animation controller graph shown through the same widget layer.
    pub anim_editor: crate::anim_state_graph::AnimStateEditor,
    pub anim_gui: crate::gui_widgets::GuiFrame,
    /// Content-hash watcher driving the asset-browser cards.
    pub asset_reload: crate::asset_hot_reload::HotReloadPipeline,
    /// Multi-document prefab/scene editing workspace.
    pub content_workspace: crate::editor_content_workflow::ContentDocumentWorkspace,
    /// Dockable panel layout and keybinding command dispatch.
    pub workspace: crate::editor_workspace::EditorWorkspace,
    pub workspace_gui: crate::gui_widgets::GuiFrame,
    /// Last command dispatched from a routed OS key event.
    pub last_command: String,
    /// Topmost widget under the most recently routed pointer position.
    pub hovered_widget: Option<usize>,
    /// Editable gameplay behavior graph.
    pub behavior_editor: crate::behavior_runtime::BehaviorEditor,
    pub behavior_gui: crate::gui_widgets::GuiFrame,
    /// Editable ability definition graph.
    pub ability_editor: crate::gameplay_abilities::AbilityEditor,
    pub ability_gui: crate::gui_widgets::GuiFrame,
    /// Editable terrain splat layer document.
    pub splat_editor: crate::terrain_splat::SplatEditor,
}

impl Default for EditorSurface {
    fn default() -> Self {
        Self {
            config: WindowConfig::default(),
            panels: vec![EditorPanel::Scene, EditorPanel::Viewport, EditorPanel::Inspector, EditorPanel::Console],
            selection: Vec::new(),
            frames: 0,
            viewport: crate::editor_authoring::ViewportCamera::default(),
            gizmo_mode: crate::editor_authoring::GizmoMode::Translate, // aikit:allow-secret -- Rust module path, not a credential
            hovered_gizmo: None,
            selected_transform: crate::scene::Transform::default(),
            widgets: crate::editor_widgets::WidgetFrame::empty(),
            graph: crate::node_graph_editor::NodeGraph::new(),
            property_rows: Vec::new(),
            interaction: crate::editor_interaction::EditorInteraction::new(
                crate::node_graph_editor::NodeGraph::new()),
            gui: crate::gui_widgets::GuiFrame::default(),
            script_editor: crate::visual_script::VisualScriptEditor::new(
                crate::visual_script::ScriptGraph::new()),
            script_gui: crate::gui_widgets::GuiFrame::default(),
            anim_editor: crate::anim_state_graph::AnimStateEditor::new(
                crate::anim_state_graph::AnimControllerGraph::new()),
            anim_gui: crate::gui_widgets::GuiFrame::default(),
            asset_reload: crate::asset_hot_reload::HotReloadPipeline::new(),
            content_workspace: crate::editor_content_workflow::ContentDocumentWorkspace::new(),
            workspace: crate::editor_workspace::EditorWorkspace::new("default")
                .expect("default workspace is valid"),
            workspace_gui: crate::gui_widgets::GuiFrame::default(),
            last_command: String::new(), hovered_widget: None,
            behavior_editor: crate::behavior_runtime::BehaviorEditor::new(
                crate::behavior_tree::BehaviorTree::new(
                    crate::behavior_tree::BehaviorNode::Action("idle".to_string()))),
            behavior_gui: crate::gui_widgets::GuiFrame::default(),
            ability_editor: crate::gameplay_abilities::AbilityEditor::new(vec![
                crate::gameplay_abilities::AbilityDefinition::new(
                    "strike", "Strike", 1.0, 0.0, vec![]).unwrap(),
            ]).expect("default ability editor is valid"),
            ability_gui: crate::gui_widgets::GuiFrame::default(),
            splat_editor: crate::terrain_splat::SplatEditor::new(
                crate::terrain_splat::SplatDocument::new(
                    "default", 8,
                    vec![crate::terrain_splat::SplatLayer::new(
                        "grass", "Grass", crate::math3d::Vec3::new(0.2, 0.5, 0.15),
                        0.8, 0.0, 0.0, 0.0,
                    ).expect("default splat layer is valid")],
                ).expect("default splat document is valid"),
            ).expect("default splat editor is valid"),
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

    pub fn viewport(&self) -> &crate::editor_authoring::ViewportCamera { &self.viewport }
    pub fn gizmo_mode(&self) -> crate::editor_authoring::GizmoMode { self.gizmo_mode }
    pub fn hovered_gizmo(&self) -> Option<usize> { self.hovered_gizmo }

    /// Mirror the authoritative editor session's viewport, gizmo mode and selection.
    pub fn sync_from_editor(&mut self, state: &crate::editor_state::EditorState) {
        self.viewport = state.viewport;
        self.gizmo_mode = state.gizmo_mode;
        self.selection = state.selection().to_vec();
        self.selected_transform = self.selection.first()
            .and_then(|id| state.scene().root.find_by_name(id))
            .map(|node| node.transform.clone())
            .unwrap_or_default();
    }

    /// Projected gizmo handles for the current viewport and selection.
    pub fn gizmo_handles(
        &self, width: usize, height: usize,
    ) -> Result<Vec<crate::editor_authoring::GizmoHandle>> {
        crate::editor_authoring::gizmo_handles(
            &self.viewport, self.gizmo_mode, &self.selected_transform, width, height)
    }

    /// Build the coloured gizmo overlay mesh.
    pub fn gizmo_mesh(
        &self, width: usize, height: usize,
    ) -> Result<crate::editor_gizmo_render::GizmoMesh> {
        crate::editor_gizmo_render::build_gizmo_mesh(&self.gizmo_handles(width, height)?, width, height)
    }

    /// Set the inspector fields from a transform and material.
    pub fn set_inspector(
        &mut self, transform: &crate::scene::Transform, material: Option<crate::geometry::Material>,
    ) -> Result<()> {
        self.widgets.rows = crate::editor_widgets::inspector_rows(transform, material)?;
        Ok(())
    }

    /// Set timeline time, duration and event labels.
    pub fn set_timeline(
        &mut self, time: f64, duration: f64, events: &[(f64, String)],
    ) -> Result<()> {
        self.widgets.timeline = crate::editor_widgets::timeline_layout(
            time, duration, events, self.config.width as usize, self.config.height as usize)?;
        Ok(())
    }

    /// Set the sorted asset-browser entries.
    pub fn set_assets(&mut self, entries: &[(String, String)]) -> Result<()> {
        self.widgets.cards = crate::editor_widgets::asset_cards(
            entries, self.config.width as usize, self.config.height as usize)?;
        Ok(())
    }

    /// Mirror the authoritative graph state into the windowed surface.
    pub fn sync_graph_from_editor(&mut self, state: &crate::editor_state::EditorState) {
        self.graph = state.graph.clone();
        self.interaction = state.interaction.clone();
    }

    /// Replace the interactive graph from a fresh node-graph state.
    pub fn set_interaction_graph(&mut self, graph: crate::node_graph_editor::NodeGraph) {
        self.graph = graph.clone();
        self.interaction = crate::editor_interaction::EditorInteraction::new(graph);
    }

    pub fn interaction(&self) -> &crate::editor_interaction::EditorInteraction { &self.interaction }

    /// Feed a synthetic pointer event through the live surface.
    pub fn pointer_event(
        &mut self, phase: crate::editor_interaction::PointerPhase,
        button: PointerButton, x: f64, y: f64,
    ) -> Result<Value> {
        let report = self.interaction.pointer(
            &crate::editor_interaction::PointerEvent::new(phase, button, x, y)?)?;
        self.graph = self.interaction.graph().clone();
        Ok(report)
    }

    pub fn set_property_rows(&mut self, rows: Vec<crate::node_graph_editor::PropertyRow>) {
        self.property_rows = rows;
    }

    /// Resolve an asset drop onto the mirrored node graph.
    pub fn drop_asset(
        &self, asset: &str, point: [f64; 2], radius: f64,
    ) -> Option<String> {
        crate::node_graph_editor::resolve_drop(&self.graph, asset, point, radius)
    }

    /// Rebuild the retained-mode GUI from the current widget descriptors.
    pub fn rebuild_gui(&mut self, width: usize, height: usize) -> Result<()> {
        self.gui = crate::gui_widgets::build_gui_frame(&self.widgets, width, height)?;
        Ok(())
    }

    /// Rebuild the visual-script graph widgets for the editor overlay.
    pub fn rebuild_script_gui(&mut self, width: usize, height: usize) -> Result<()> {
        self.script_gui = self.script_editor.to_gui_frame(width as f64, height as f64)?;
        Ok(())
    }

    /// Hit-test the drawn GUI widgets under a pointer position.
    pub fn pick_gui(&self, x: f64, y: f64) -> Option<usize> {
        crate::gui_widgets::pick_gui_widget(&self.gui, x, y)
    }

    /// Rebuild the animation controller graph widgets for the editor overlay.
    pub fn rebuild_anim_gui(&mut self, width: usize, height: usize) -> Result<()> {
        self.anim_gui = self.anim_editor.to_gui_frame(width as f64, height as f64)?;
        Ok(())
    }

    /// Hit-test a visual-script node or link widget.
    pub fn pick_script_gui(&self, x: f64, y: f64) -> Option<usize> {
        crate::gui_widgets::pick_gui_widget(&self.script_gui, x, y)
    }

    /// Hit-test an animation state or transition widget.
    pub fn pick_anim_gui(&self, x: f64, y: f64) -> Option<usize> {
        crate::gui_widgets::pick_gui_widget(&self.anim_gui, x, y)
    }

    /// Scan supplied asset contents and return deterministic reload decisions.
    pub fn scan_assets(
        &mut self, contents: &BTreeMap<String, Vec<u8>>,
    ) -> Result<crate::asset_hot_reload::ReloadTick> {
        self.asset_reload.scan(contents)
    }

    /// Refresh asset-browser cards from the latest reload scan.
    pub fn refresh_asset_browser(&mut self, width: usize, height: usize) -> Result<()> {
        self.asset_reload.apply_to_browser(&mut self.widgets, width, height)
    }

    /// Refresh asset-browser cards from open content documents.
    pub fn refresh_content_browser(&mut self, width: usize, height: usize) -> Result<()> {
        self.content_workspace.apply_to_browser(&mut self.widgets, width, height)
    }

    /// Rebuild the dockable panel widgets from the current workspace layout.
    pub fn rebuild_workspace_gui(&mut self, width: usize, height: usize) -> Result<()> {
        self.workspace_gui = self.workspace.to_gui_frame(width as f64, height as f64)?;
        Ok(())
    }

    /// Dispatch an editor command through the workspace keybindings.
    pub fn dispatch_key(&mut self, key: &str) -> Result<String> {
        self.workspace.dispatch_key(key)
    }

    /// Rebuild the behavior graph widgets from the editor state.
    pub fn rebuild_behavior_gui(&mut self, width: usize, height: usize) -> Result<()> {
        self.behavior_gui = self.behavior_editor.to_gui_frame(width as f64, height as f64)?;
        Ok(())
    }

    /// Hit-test a behavior graph widget.
    pub fn pick_behavior_gui(&self, x: f64, y: f64) -> Option<usize> {
        crate::gui_widgets::pick_gui_widget(&self.behavior_gui, x, y)
    }

    /// Rebuild the ability graph widgets from the editor state.
    pub fn rebuild_ability_gui(&mut self, width: usize, height: usize) -> Result<()> {
        self.ability_gui = self.ability_editor.to_gui_frame(width as f64, height as f64)?;
        Ok(())
    }

    /// Hit-test an ability graph widget.
    pub fn pick_ability_gui(&self, x: f64, y: f64) -> Option<usize> {
        crate::gui_widgets::pick_gui_widget(&self.ability_gui, x, y)
    }

    /// Refresh asset-browser cards from the splat layer document.
    pub fn refresh_splat_browser(&mut self, width: usize, height: usize) -> Result<()> {
        self.widgets.cards = self.splat_editor.refresh_browser(width, height)?;
        Ok(())
    }

    /// Route an OS key with modifier state into command dispatch.
    pub fn route_key(
        &mut self, key: &str, ctrl: bool, alt: bool, shift: bool,
    ) -> Result<Option<String>> {
        let combo = crate::winit_event_router::key_combo(key, ctrl, alt, shift);
        if combo.is_empty() { self.last_command.clear(); return Ok(None); }
        match self.dispatch_key(&combo) {
            Ok(command) => { self.last_command = command.clone(); Ok(Some(command)) },
            Err(_) => { self.last_command.clear(); Ok(None) },
        }
    }

    /// Route an OS pointer event into widget picking and graph interaction.
    pub fn route_pointer(
        &mut self, x: f64, y: f64, pressed: bool, button: PointerButton,
    ) -> Result<Option<usize>> {
        self.hovered_widget = crate::gui_widgets::pick_gui_widget(&self.workspace_gui, x, y)
            .or_else(|| self.pick_script_gui(x, y))
            .or_else(|| self.pick_anim_gui(x, y));
        if pressed {
            let phase = crate::editor_interaction::PointerPhase::Down;
            let _ = self.pointer_event(phase, button, x, y);
            let event = crate::editor_interaction::PointerEvent::new(phase, button, x, y)?;
            let _ = self.script_editor.pointer(&event);
            let _ = self.anim_editor.pointer(&event);
        }
        Ok(self.hovered_widget)
    }

    /// Route an OS resize into the window config and retained GUI layouts.
    pub fn route_resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("window resize needs positive dimensions"));
        }
        self.config.width = width;
        self.config.height = height;
        self.rebuild_workspace_gui(width as usize, height as usize)?;
        self.rebuild_gui(width as usize, height as usize)?;
        Ok(())
    }

    pub fn widgets_report(&self) -> Value { self.widgets.report() }
    pub fn widget_frame(&self) -> crate::editor_widgets::WidgetFrame { self.widgets.clone() }

    /// Hit-test asset cards, then inspector rows.
    pub fn pick_widget(
        &mut self, x: f64, y: f64, width: usize, height: usize,
    ) -> Option<String> {
        if let Some(index) = crate::editor_widgets::pick_card(&self.widgets.cards, x, y) {
            return Some(self.widgets.cards[index].name.clone());
        }
        if width == 0 || height == 0 { return None; }
        self.widgets.rows.iter().find(|row| {
            x >= row.rect[0] && x <= row.rect[2] && y >= row.rect[1] && y <= row.rect[3]
        }).map(|row| row.label.clone())
    }

    /// Hit-test a pointer position against the projected gizmo axes.
    pub fn pick(&mut self, x: f64, y: f64, width: usize, height: usize) -> Option<usize> {
        let handles = self.gizmo_handles(width, height).ok()?;
        self.hovered_gizmo = crate::editor_gizmo_render::pick_gizmo(&handles, x, y, 6.0);
        self.hovered_gizmo
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "window": self.config.to_json(),
            "panels": self.panels.iter().map(|panel| panel.as_str()).collect::<Vec<_>>(),
            "selection": self.selection,
            "frames": self.frames,
            "viewport": self.viewport.report(),
            "gizmo": {
                "mode": self.gizmo_mode.as_str(), "hovered": self.hovered_gizmo,
            },
            "widgets": self.widgets.report(),
            "graph": self.graph.report(),
            "interaction": self.interaction.report(),
            "gui": self.gui.report(),
            "script_editor": self.script_editor.report(),
            "script_gui": self.script_gui.report(),
            "anim_editor": self.anim_editor.report(),
            "anim_gui": self.anim_gui.report(),
            "asset_reload": self.asset_reload.report(),
            "content_workspace": self.content_workspace.report(),
            "workspace": self.workspace.report(),
            "workspace_gui": self.workspace_gui.report(),
            "behavior_editor": self.behavior_editor.report(),
            "behavior_gui": self.behavior_gui.report(),
            "ability_editor": self.ability_editor.report(),
            "ability_gui": self.ability_gui.report(),
            "splat_editor": self.splat_editor.report(),
            "last_command": self.last_command,
            "hovered_widget": self.hovered_widget,
            "properties": self.property_rows.iter().map(|row| json!({
                "label": row.label, "value": row.value, "rect": row.rect,
            })).collect::<Vec<_>>(),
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

    /// Run the winit event loop, routing OS input into the editor surface.
    #[allow(deprecated)]
    pub fn run(self, surface: &mut EditorSurface) -> Option<()> {
        use winit::event::{ElementState, Event, WindowEvent};
        use winit::keyboard::{ModifiersState, PhysicalKey};
        let Self { _event_loop: event_loop, window } = self;
        let mut modifiers = (false, false, false);
        let mut cursor = (0.0_f64, 0.0_f64);
        event_loop.run(|event, event_loop| {
            match event {
                Event::WindowEvent { event, .. } => match event {
                    WindowEvent::CloseRequested => event_loop.exit(),
                    WindowEvent::Resized(size) => {
                        let _ = surface.route_resize(size.width.max(1), size.height.max(1));
                    },
                    WindowEvent::ModifiersChanged(state) => {
                        let state = state.state();
                        modifiers = (
                            state.contains(ModifiersState::CONTROL),
                            state.contains(ModifiersState::ALT),
                            state.contains(ModifiersState::SHIFT),
                        );
                    },
                    WindowEvent::KeyboardInput { event: key, .. } => {
                        if key.state == ElementState::Pressed {
                            let name = match key.physical_key {
                                PhysicalKey::Code(code) => {
                                    crate::winit_event_router::winit_key_code_name(code)
                                },
                                PhysicalKey::Unidentified(_) => String::new(),
                            };
                            let _ = surface.route_key(&name, modifiers.0, modifiers.1, modifiers.2);
                        }
                    },
                    WindowEvent::CursorMoved { position, .. } => {
                        cursor = (position.x, position.y);
                        let _ = surface.route_pointer(position.x, position.y, false, PointerButton::Left);
                    },
                    WindowEvent::MouseInput { state, button, .. } => {
                        let pressed = state == ElementState::Pressed;
                        let mapped = crate::winit_event_router::winit_mouse_button(button);
                        let _ = surface.route_pointer(cursor.0, cursor.1, pressed, mapped);
                    },
                    WindowEvent::RedrawRequested => {
                        surface.tick();
                        window.request_redraw();
                    },
                    _ => {},
                },
                _ => {},
            }
        }).ok()?;
        Some(())
    }
    /// Translate a window pointer position into a gizmo axis hit test.
    pub fn pick(&self, surface: &mut EditorSurface, x: f64, y: f64) -> Option<usize> {
        let size = self.window.inner_size();
        surface.pick(x, y, size.width as usize, size.height as usize)
    }

    /// Translate a host pointer event into a graph interaction on the surface.
    pub fn dispatch_pointer(
        &self, surface: &mut EditorSurface, button: PointerButton,
        x: f64, y: f64, pressed: bool,
    ) {
        let phase = if pressed {
            crate::editor_interaction::PointerPhase::Down
        } else {
            crate::editor_interaction::PointerPhase::Up
        };
        let _ = surface.pointer_event(phase, button, x, y);
    }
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
