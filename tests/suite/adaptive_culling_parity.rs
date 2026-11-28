//! Failing-first tests for the adaptive culling decision.
//!
//! The decision is a pure function of reported facts (instance count, pixel
//! count, cheap visible-fraction sample) so it can be tested offline without a
//! GPU. These tests were written before the implementation existed.

use keystone::instance_stream::{
    estimate_visible_fraction, should_cull, Frustum,
};
use keystone::math3d::{Mat4, Vec3};

#[test]
fn small_resolution_dense_field_skips_culling() {
    // 320x240 with ~50% visible: the pure-Rust plane tests cost more than the
    // GPU work they save (measured regression 592 -> 338 FPS in release).
    assert!(!should_cull(100_000, 320 * 240, 0.505));
}

#[test]
fn large_resolution_dense_field_culls() {
    // 1920x1080 with the same field: GPU work saved dominates the CPU cost.
    assert!(should_cull(100_000, 1920 * 1080, 0.505));
}

#[test]
fn tiny_fields_never_cull() {
    assert!(!should_cull(10, 1920 * 1080, 0.0));
    assert!(!should_cull(999, 1920 * 1080, 0.0));
}

#[test]
fn mostly_visible_field_skips_culling() {
    assert!(!should_cull(100_000, 1920 * 1080, 0.99));
}

#[test]
fn visible_fraction_estimate_is_bounded() {
    let frustum = Frustum::from_view_projection(&Mat4::identity());
    let mut models = Vec::new();
    for x in [0.0f32, 5.0, 0.0, 5.0] {
        let mut matrix = [0f32; 16];
        matrix[0] = 1.0;
        matrix[5] = 1.0;
        matrix[10] = 1.0;
        matrix[15] = 1.0;
        matrix[12] = x;
        models.extend_from_slice(&matrix);
    }
    assert!(frustum.contains_sphere(Vec3::ZERO, 0.0));
    let fraction = estimate_visible_fraction(&models, frustum, 256);
    assert!((0.0..=1.0).contains(&fraction), "fraction={fraction}");
    // The identity frustum is roughly the [-1,1] cube; x=0 is inside, x=5 out.
    assert!((fraction - 0.5).abs() < 1e-9, "fraction={fraction}");
    // Any sample limit yields a bounded fraction; empty streams assume all
    // instances are drawn so the caller skips culling.
    assert!((0.0..=1.0).contains(&estimate_visible_fraction(&models, frustum, 1)));
    assert!((0.0..=1.0).contains(&estimate_visible_fraction(&models, frustum, 0)));
    assert_eq!(estimate_visible_fraction(&[], frustum, 256), 1.0);
}
