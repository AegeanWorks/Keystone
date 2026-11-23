#![cfg(feature = "gpu")]

#[test]
fn probe_timestamp_support() {
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    })) else {
        println!("PROBE: no adapter");
        return;
    };
    println!("PROBE adapter: {}", adapter.get_info().name);
    println!("PROBE timestamp_query: {}", adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY));
}
