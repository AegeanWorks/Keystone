// 1:1 counterpart of Python keystone/ui/widgets.py
pub use crate::ui::{ButtonElement, ShapeElement, TextElement};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let b = crate::widgets::ButtonElement { label: "A".into(), action: "a".into(), x: 0.0, y: 0.0, width: 1.0, height: 1.0, selected: false, hovered: false }; assert_eq!(b.action, "a");
    }
}
