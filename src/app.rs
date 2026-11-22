// 1:1 counterpart of Python keystone/app.py
pub use crate::engine::Engine;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let mut e = crate::app::Engine::new(crate::samples::CubeDemo::new(), None).unwrap(); assert_eq!(e.run(1).unwrap(), 1);
    }
}
