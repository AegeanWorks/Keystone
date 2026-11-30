//! Failing-first tests for pure packed-model frustum culling (no GPU, no I/O).

use keystone::camera::PerspectiveCamera;
use keystone::instance_stream::{cull_models_frustum, Frustum}; // aikit:allow-secret -- Rust module path, not a credential
use keystone::math3d::{Mat4, Vec3};

fn packed(z: f64) -> Vec<f32> {
    Mat4::translation(0.0, 0.0, z).m.iter().map(|&value| value as f32).collect()
}

#[test]
fn culls_models_behind_the_camera() {
    let camera = PerspectiveCamera::new(Vec3::new(0.0, 0.0, 10.0), 0.0, 0.0);
    let frustum = Frustum::from_camera(&camera, 1.0).unwrap();

    let mut models = Vec::new();
    models.extend(packed(0.0));   // in front
    models.extend(packed(-5.0));  // in front
    models.extend(packed(50.0));  // behind the camera

    let visible = cull_models_frustum(&models, frustum);
    assert_eq!(visible.len(), 32, "two of three matrices must survive culling");
    assert_eq!(&visible[..16], &models[..16]);
    assert_eq!(&visible[16..], &models[16..32]);
}

#[test]
fn culling_is_pure_and_deterministic() {
    let camera = PerspectiveCamera::new(Vec3::new(0.0, 5.0, 40.0), 0.0, 0.0);
    let frustum = Frustum::from_camera(&camera, 4.0 / 3.0).unwrap();
    let models: Vec<f32> = (0..2000)
        .flat_map(|index| packed((index % 100) as f64 * -2.0))
        .collect();
    let first = cull_models_frustum(&models, frustum);
    let second = cull_models_frustum(&models, frustum);
    assert_eq!(first, second);
    assert!(first.len() <= models.len());
    assert_eq!(first.len() % 16, 0, "only whole matrices may be emitted");
}
