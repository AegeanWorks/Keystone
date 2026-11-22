// 1:1 counterpart of Python keystone/gpu/sprites.py
pub use crate::gpu_passes::SpriteBuffer;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let mut s = crate::sprites::SpriteBuffer::new(); s.push(crate::scene::Sprite::default()); assert_eq!(s.draw_report()["sprites"], 1);
    }
}
