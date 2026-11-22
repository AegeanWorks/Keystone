// 1:1 counterpart of Python keystone/ui/canvas.py
pub use crate::ui::{ButtonElement, Canvas, ShapeElement, TextElement};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let mut c = crate::canvas::Canvas::new(); c.add_text("hi", 1.0, 2.0, 1.0, crate::math3d::Vec3::ONE).unwrap(); assert_eq!(c.text_elements[0].text, "HI");
    }
}
