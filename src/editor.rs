// 1:1 counterpart of Python keystone/web/editor.py
pub use crate::web_routes::{editor_examples, editor_schema};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::editor::editor_schema()["editor_schema"], 66);
    }
}
