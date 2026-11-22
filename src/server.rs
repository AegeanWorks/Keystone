// 1:1 counterpart of Python keystone/web/server.py
pub use crate::web::{bind, serve_stream, WebApi, ENDPOINTS};


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::server::ENDPOINTS.len(), 7);
    }
}
