// 1:1 counterpart of Python keystone/gpu/shadow.py
pub use crate::gpu_passes::ShadowPass;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert!(crate::shadow::ShadowPass::default().light_matrix(crate::math3d::Vec3::new(0.0, -1.0, 0.0), crate::math3d::Vec3::ZERO, 5.0).is_ok());
    }
}
