//! Failing-first tests for observable persistent-GPU-resource reuse.
//!
//! The functional core here is the cache key/stats projection; the shell is
//! the wgpu device. These tests prove repeated renders do not rebuild shaders,
//! pipelines or render targets.

#![cfg(feature = "gpu")]

use keystone::gpu_device::WgpuDevice;

#[test]
fn repeated_triangle_renders_reuse_pipeline_and_target() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping cache reuse check");
        return;
    };
    let before = device.cache_stats();
    device.render_triangle(64, 64).unwrap();
    let after_first = device.cache_stats();
    device.render_triangle(64, 64).unwrap();
    let after_second = device.cache_stats();

    assert_eq!(after_second.pipeline_builds, after_first.pipeline_builds,
               "the triangle pipeline must be built once, not per frame");
    assert!(after_second.pipeline_hits > after_first.pipeline_hits,
            "the second render must register a pipeline cache hit");
    assert_eq!(after_second.target_builds, after_first.target_builds,
               "a same-size target must be reused");
    assert!(after_second.target_hits > after_first.target_hits);
    assert!(after_second.pipeline_builds >= before.pipeline_builds);
}

#[test]
fn repeated_renders_reuse_one_readback_buffer() {
    let Some(device) = WgpuDevice::new() else {
        println!("no GPU adapter; skipping readback reuse check");
        return;
    };
    let before = device.cache_stats();
    device.render_triangle(64, 64).unwrap();
    let after_first = device.cache_stats();
    device.render_triangle(64, 64).unwrap();
    let after_second = device.cache_stats();

    assert_eq!(after_first.readback_builds, before.readback_builds + 1,
               "the first render must allocate exactly one readback buffer");
    assert_eq!(after_second.readback_builds, after_first.readback_builds,
               "a second same-size render must not allocate another readback buffer");
    assert!(after_second.readback_reuses > after_first.readback_reuses,
            "the second render must reuse (map directly) the cached buffer");
}

#[test]
fn cache_stats_report_is_stable_json() {
    let stats = keystone::gpu_device::GpuCacheStats::default();
    let report = stats.report();
    assert_eq!(report["schema"], 1);
    assert_eq!(report["pipeline_builds"], 0);
    assert_eq!(report["readback_builds"], 0);
    assert_eq!(report["readback_reuses"], 0);
}
