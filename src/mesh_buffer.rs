//! GPU mesh upload helpers (port of `keystone/gpu/mesh_buffer.py`).

pub use crate::gpu::GpuMesh;

pub const STRIDE: usize = 11 * 4;
pub const POSITION_OFFSET: usize = 0;
pub const NORMAL_OFFSET: usize = 3 * 4;
pub const UV_OFFSET: usize = 6 * 4;
pub const COLOR_OFFSET: usize = 8 * 4;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    #[test]
    fn interleaved_layout_matches_stride() {
        assert_eq!(STRIDE, 44);
        let gpu = GpuMesh::new(primitives::cube_default());
        assert_eq!(gpu.vertices.len() / gpu.vertex_count(), STRIDE / 4);
    }
}
