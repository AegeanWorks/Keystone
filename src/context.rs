// 1:1 counterpart of Python keystone/gpu/context.py
pub use crate::gpu::{require_opengl_33, RenderContext, KEY_NAMES};
pub fn key_names() -> &'static [&'static str] { KEY_NAMES }


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::context::key_names().len(), 30); assert!(crate::context::require_opengl_33("3.3").is_ok());
    }
}
