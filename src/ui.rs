//! Human-facing UI canvas, menu and overlay (ports of `keystone/ui/*`).

use crate::error::{KeystoneError, Result};
use crate::math3d::Vec3;
use serde_json::{json, Value};

pub const DEFAULT_ITEMS: &[&str] = &["resume", "toggle_ui", "quit"];

/// One text label in top-left pixel coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct TextElement {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub color: Vec3,
}

/// One clickable button with an action name.
#[derive(Debug, Clone, PartialEq)]
pub struct ButtonElement {
    pub label: String,
    pub action: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub selected: bool,
    pub hovered: bool,
}

/// One colored rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeElement {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: Vec3,
}

/// A collection of UI elements drawn in insertion order.
#[derive(Debug, Default)]
pub struct Canvas {
    pub text_elements: Vec<TextElement>,
    pub buttons: Vec<ButtonElement>,
    pub shapes: Vec<ShapeElement>,
}

impl Canvas {
    pub fn new() -> Self { Self::default() }

    pub fn add_text(
        &mut self, text: &str, x: f64, y: f64, scale: f64, color: Vec3,
    ) -> Result<()> {
        if !x.is_finite() || !y.is_finite() || !scale.is_finite() || scale <= 0.0 {
            return Err(KeystoneError::invalid("text position and scale must be finite"));
        }
        self.text_elements.push(TextElement {
            text: text.to_uppercase(), x, y, scale, color,
        });
        Ok(())
    }

    pub fn add_button(&mut self, label: &str, action: &str, x: f64, y: f64) -> Result<()> {
        if label.trim().is_empty() || action.trim().is_empty() {
            return Err(KeystoneError::invalid("button label and action must be non-blank"));
        }
        self.buttons.push(ButtonElement {
            label: label.to_uppercase(), action: action.to_string(),
            x, y, width: 160.0, height: 32.0, selected: false, hovered: false,
        });
        Ok(())
    }

    pub fn add_shape(&mut self, x: f64, y: f64, width: f64, height: f64, color: Vec3) -> Result<()> {
        if width < 0.0 || height < 0.0 { return Err(KeystoneError::invalid("shape dimensions must be non-negative")); }
        self.shapes.push(ShapeElement { x, y, width, height, color });
        Ok(())
    }

    pub fn hit_test(&self, x: f64, y: f64) -> Option<&str> {
        self.buttons.iter().find(|button| {
            x >= button.x && x <= button.x + button.width
                && y >= button.y && y <= button.y + button.height
        }).map(|button| button.action.as_str())
    }

    /// Interleaved `x, y, r, g, b, a` vertices for all rectangles.
    pub fn vertices(&self) -> Vec<f32> {
        let mut out = Vec::new();
        let push_quad = |out: &mut Vec<f32>, x: f64, y: f64, width: f64, height: f64, color: Vec3| {
            let corners = [
                (x, y), (x + width, y), (x + width, y + height),
                (x, y), (x + width, y + height), (x, y + height),
            ];
            for (px, py) in corners {
                out.extend_from_slice(&[
                    px as f32, py as f32,
                    color.x as f32, color.y as f32, color.z as f32, 1.0,
                ]);
            }
        };
        for shape in &self.shapes {
            push_quad(&mut out, shape.x, shape.y, shape.width, shape.height, shape.color);
        }
        for button in &self.buttons {
            push_quad(&mut out, button.x, button.y, button.width, button.height, Vec3::new(0.2, 0.3, 0.4));
        }
        for text in &self.text_elements {
            push_quad(&mut out, text.x, text.y, text.scale * 8.0 * text.text.len() as f64, text.scale * 12.0, text.color);
        }
        out
    }

    pub fn clear(&mut self) {
        self.text_elements.clear();
        self.buttons.clear();
        self.shapes.clear();
    }
}

/// Stable top-left pixel metadata for labels and buttons.
pub fn describe_canvas(canvas: &Canvas, paused: bool, visible: bool) -> Value {
    let r = |value: f64| (value * 100.0).round() / 100.0;
    json!({
        "visible": visible,
        "paused": paused,
        "labels": canvas.text_elements.iter().map(|element| json!({
            "text": element.text,
            "x": r(element.x),
            "y": r(element.y),
            "scale": element.scale,
            "color": [r(element.color.x), r(element.color.y), r(element.color.z)],
        })).collect::<Vec<_>>(),
        "buttons": canvas.buttons.iter().map(|element| json!({
            "label": element.label,
            "action": element.action,
            "rect": [r(element.x), r(element.y), r(element.width), r(element.height)],
            "selected": element.selected,
            "hovered": element.hovered,
        })).collect::<Vec<_>>(),
    })
}

/// A keyboard-navigable menu with a selected index.
#[derive(Debug, Clone)]
pub struct Menu {
    pub items: Vec<String>,
    pub index: usize,
}

impl Menu {
    pub fn new(items: &[&str]) -> Self {
        Self { items: items.iter().map(|s| s.to_string()).collect(), index: 0 }
    }

    pub fn with_defaults() -> Self { Self::new(DEFAULT_ITEMS) }

    pub fn move_by(&mut self, delta: isize) {
        if self.items.is_empty() { return; }
        let count = self.items.len() as isize;
        self.index = ((self.index as isize + delta).rem_euclid(count)) as usize;
    }

    pub fn action(&self) -> &str {
        self.items.get(self.index).map(String::as_str).unwrap_or("")
    }
}

/// The human overlay: a visible canvas plus a selection menu.
#[derive(Debug)]
pub struct HumanOverlay {
    pub canvas: Canvas,
    pub menu: Menu,
    pub visible: bool,
}

impl HumanOverlay {
    pub fn new(items: &[&str]) -> Self {
        Self { canvas: Canvas::new(), menu: Menu::new(items), visible: true }
    }

    pub fn with_defaults() -> Self { Self::new(DEFAULT_ITEMS) }

    pub fn toggle(&mut self) { self.visible = !self.visible; }

    pub fn hit_test(&self, x: f64, y: f64) -> Option<&str> { self.canvas.hit_test(x, y) }

    pub fn render(&mut self, paused: bool) -> Result<Value> {
        self.canvas.clear();
        self.canvas.add_text("Keystone", 16.0, 16.0, 1.0, Vec3::ONE)?;
        for (index, action) in self.menu.items.iter().enumerate() {
            self.canvas.add_button(action, action, 16.0, 40.0 + index as f64 * 36.0)?;
        }
        if let Some(button) = self.canvas.buttons.get_mut(self.menu.index) {
            button.selected = true;
        }
        Ok(describe_canvas(&self.canvas, paused, self.visible))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_reports_labels_buttons_and_hit_tests() {
        let mut canvas = Canvas::new();
        canvas.add_text("hi", 10.0, 20.0, 1.5, Vec3::ONE).unwrap();
        canvas.add_button("Resume", "resume", 0.0, 0.0).unwrap();
        let report = describe_canvas(&canvas, true, false);
        assert_eq!(report["visible"], false);
        assert_eq!(report["paused"], true);
        assert_eq!(report["labels"][0]["text"], "HI");
        assert_eq!(report["buttons"][0]["action"], "resume");
        assert_eq!(canvas.hit_test(5.0, 5.0), Some("resume"));
        assert_eq!(canvas.hit_test(500.0, 5.0), None);
        canvas.clear();
        assert!(canvas.buttons.is_empty());
    }

    #[test]
    fn menu_and_overlay_navigation() {
        let mut overlay = HumanOverlay::with_defaults();
        assert_eq!(overlay.menu.action(), "resume");
        overlay.menu.move_by(-1);
        assert_eq!(overlay.menu.action(), "quit");
        overlay.menu.move_by(1);
        assert_eq!(overlay.menu.action(), "resume");
        let report = overlay.render(true).unwrap();
        assert_eq!(report["buttons"].as_array().unwrap().len(), 3);
        overlay.toggle();
        assert!(!overlay.visible);
    }
}
