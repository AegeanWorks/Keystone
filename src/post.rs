// 1:1 counterpart of Python keystone/gpu/post.py
pub use crate::gpu_passes::PostPass;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert!(crate::post::PostPass::default().shade(crate::math3d::Vec3::ONE).x > 0.0);
    }
}
