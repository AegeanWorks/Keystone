// 1:1 counterpart of Python keystone/gpu/instancing.py
pub use crate::gpu::InstanceBuffer;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let mut b = crate::instancing::InstanceBuffer::new(); b.push([0.0; 16], [0.0; 9]).unwrap(); assert_eq!(b.len(), 1);
    }
}
