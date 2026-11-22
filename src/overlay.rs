// 1:1 counterpart of Python keystone/ui/overlay.py
pub use crate::ui::HumanOverlay;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::overlay::HumanOverlay::with_defaults().render(false).unwrap()["visible"], true);
    }
}
