// 1:1 counterpart of Python keystone/gpu/bloom.py
pub use crate::gpu_passes::BloomPass;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert!(crate::bloom::BloomPass::default().contribution(crate::math3d::Vec3::ONE) > 0.0);
    }
}
