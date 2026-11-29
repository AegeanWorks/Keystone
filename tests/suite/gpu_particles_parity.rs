//! GPU compute particle simulation contracts.

use keystone as k;
use k::gpu_particles::{ComputeEmitter, ParticleComputeWorld};
use k::math3d::Vec3;

fn emitter(id: &str, seed: u64) -> ComputeEmitter {
    ComputeEmitter::new(id, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0),
        2.0, 0.35, seed).unwrap()
}

fn world(seed: u64) -> ParticleComputeWorld {
    let mut world = ParticleComputeWorld::new(128).unwrap();
    world.add_emitter(emitter("spark", seed)).unwrap();
    world
}

#[test]
fn emitters_serialize_and_worlds_replay() {
    let e = emitter("spark", 11);
    assert_eq!(ComputeEmitter::from_json(&e.to_json()).unwrap(), e);
    assert!(ComputeEmitter::new("bad", Vec3::ZERO, Vec3::UP, 0.0, 0.1, 1).is_err());
    let mut first = world(11);
    let mut replay = world(11);
    for _ in 0..4 { first.step(1.0 / 60.0).unwrap(); replay.step(1.0 / 60.0).unwrap(); }
    assert_eq!(first.report(), replay.report());
    let mut restored = ParticleComputeWorld::from_json(&first.to_json()).unwrap();
    assert_eq!(restored.report(), first.report());
    assert_eq!(restored.step(1.0 / 60.0).unwrap(), first.step(1.0 / 60.0).unwrap());
}

#[test]
fn fixed_step_emission_is_deterministic() {
    let mut first = world(7);
    let mut other = world(9);
    for _ in 0..5 { first.step(1.0 / 60.0).unwrap(); other.step(1.0 / 60.0).unwrap(); }
    assert_ne!(first.particles()[0].position, other.particles()[0].position);
    assert!(first.particles().iter().any(|particle| particle.alive()));
    assert!(ParticleComputeWorld::new(0).is_err());
    assert!(first.step(0.0).is_err());
    assert!(first.add_emitter(emitter("spark", 1)).is_err());
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_gpu_particles_are_deterministic_and_seed_dependent() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let mut first = world(11);
    for _ in 0..4 { first.step(1.0 / 60.0).unwrap(); }
    let (pixels, positions) = device.simulate_and_render_particles(&first, 64, 48).unwrap();
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert!(!positions.is_empty());
    assert_eq!((pixels.clone(), positions.clone()),
        device.simulate_and_render_particles(&first, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let mut other = world(29);
    for _ in 0..4 { other.step(1.0 / 60.0).unwrap(); }
    let (different, _) = device.simulate_and_render_particles(&other, 64, 48).unwrap();
    assert_ne!(pixels, different, "emitter seed must change particle pixels");
}

