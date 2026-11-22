//! GPU texture upload helper (port of `keystone/gpu/texture_buffer.py`).

pub use crate::gpu::GpuTexture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::TextureData;

    #[test]
    fn holds_rgba_pixels() {
        let texture = TextureData::checker(8, [0.1; 3], [0.2; 3], 2, "t").unwrap();
        let gpu = GpuTexture::new(texture);
        assert_eq!(gpu.dimensions(), (8, 8));
    }
}
