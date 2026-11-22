// 1:1 counterpart of Python keystone/ui/menu.py
pub use crate::ui::{Menu, DEFAULT_ITEMS};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::menu::Menu::with_defaults().action(), "resume");
    }
}
