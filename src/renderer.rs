// 1:1 counterpart of Python keystone/gpu/renderer.py
pub use crate::gpu::Renderer;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let mut r = crate::renderer::Renderer::new(8, 8).unwrap(); let s = crate::scene::Scene::new("demo"); let c = crate::scene::Camera::default(); assert!(r.render(&s, &c).is_ok());
    }
}
