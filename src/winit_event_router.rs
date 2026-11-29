//! Translation of winit OS events into editor commands and widget picks.

use crate::editor_interaction::PointerButton;

/// Normalize a debug-style key code into a binding key name.
pub fn key_name(code: &str) -> String {
    let code = code.trim();
    let stripped = if let Some(rest) = code.strip_prefix("Key") {
        rest
    } else if let Some(rest) = code.strip_prefix("Digit") {
        rest
    } else {
        code
    };
    stripped.to_ascii_lowercase()
}

/// Build a canonical modifier-prefixed binding key from OS modifier state.
pub fn key_combo(key: &str, ctrl: bool, alt: bool, shift: bool) -> String {
    let key = key_name(key);
    if key.is_empty() { return String::new(); }
    let mut parts = Vec::with_capacity(4);
    if alt { parts.push("alt"); }
    if ctrl { parts.push("ctrl"); }
    if shift { parts.push("shift"); }
    parts.push(key.as_str());
    parts.join("+")
}

/// Map a mouse button name to the editor's pointer button type.
pub fn mouse_button(button: &str) -> PointerButton {
    if button.eq_ignore_ascii_case("left") { PointerButton::Left }
    else { PointerButton::Right }
}

#[cfg(feature = "window")]
pub fn winit_key_code_name(code: winit::keyboard::KeyCode) -> String {
    key_name(&format!("{code:?}"))
}

#[cfg(feature = "window")]
pub fn winit_mouse_button(button: winit::event::MouseButton) -> PointerButton {
    match button {
        winit::event::MouseButton::Left => PointerButton::Left,
        _ => PointerButton::Right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combo_order_is_canonical() {
        assert_eq!(key_combo("KeyZ", true, false, true), "ctrl+shift+z");
        assert_eq!(key_combo("KeyT", true, true, false), "alt+ctrl+t");
    }

    #[test]
    fn mouse_buttons_default_to_right() {
        assert_eq!(mouse_button("LEFT"), PointerButton::Left);
        assert_eq!(mouse_button("middle"), PointerButton::Right);
    }
}
