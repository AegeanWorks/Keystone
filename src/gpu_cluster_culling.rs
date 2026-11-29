//! wgpu compute dispatch that culls clustered point lights into storage buffers.

use crate::clustered_lighting::{ClusterGrid, GpuClusterAssignment, PointLight, CLUSTER_CULL_SHADER};
use crate::error::{KeystoneError, Result};
use wgpu::util::DeviceExt;

pub const WORKGROUP_SIZE: u32 = 64;
pub const MAX_PER_CLUSTER: u32 = 16;

/// Storage buffers produced by a dispatched cluster cull.
pub struct ClusterCullBuffers {
    pub lights: wgpu::Buffer,
    pub bounds: wgpu::Buffer,
    pub counts: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub params: wgpu::Buffer,
    pub clusters: usize,
    pub dispatch_groups: u32,
    pub count_bytes: usize,
    pub index_bytes: usize,
}

fn push_f32(bytes: &mut Vec<u8>, value: f64) {
    bytes.extend_from_slice(&(value as f32).to_le_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn read_u32(bytes: &[u8], index: usize) -> u32 {
    let start = index * 4;
    u32::from_le_bytes([bytes[start], bytes[start + 1], bytes[start + 2], bytes[start + 3]])
}

/// Build the storage buffers and dispatch one compute invocation per cluster.
pub fn prepare_and_dispatch(
    device: &wgpu::Device, queue: &wgpu::Queue,
    grid: &ClusterGrid, lights: &[PointLight],
) -> Result<ClusterCullBuffers> {
    let clusters = grid.cluster_count();
    if clusters == 0 { return Err(KeystoneError::invalid("cluster grid must have clusters")); }

    let mut light_bytes = Vec::with_capacity(lights.len().max(1) * 32);
    for light in lights {
        push_f32(&mut light_bytes, light.position.x);
        push_f32(&mut light_bytes, light.position.y);
        push_f32(&mut light_bytes, light.position.z);
        push_f32(&mut light_bytes, light.radius);
        push_f32(&mut light_bytes, light.color.x);
        push_f32(&mut light_bytes, light.color.y);
        push_f32(&mut light_bytes, light.color.z);
        push_f32(&mut light_bytes, light.intensity);
    }
    if lights.is_empty() { light_bytes.resize(32, 0); }

    let mut bounds_bytes = Vec::with_capacity(clusters * 32);
    for index in 0..clusters {
        let (minimum, maximum) = grid.cluster_bounds(index)
            .ok_or_else(|| KeystoneError::invalid("cluster bounds missing"))?;
        for value in [minimum.x, minimum.y, minimum.z, 0.0] { push_f32(&mut bounds_bytes, value); }
        for value in [maximum.x, maximum.y, maximum.z, 0.0] { push_f32(&mut bounds_bytes, value); }
    }

    let mut params_bytes = Vec::with_capacity(16);
    push_u32(&mut params_bytes, lights.len() as u32);
    push_u32(&mut params_bytes, clusters as u32);
    push_u32(&mut params_bytes, MAX_PER_CLUSTER);
    push_u32(&mut params_bytes, 0);

    let storage = |label: &'static str, contents: &[u8]| -> wgpu::Buffer {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label), contents,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        })
    };
    let light_buffer = storage("cluster_lights", &light_bytes);
    let bounds_buffer = storage("cluster_bounds", &bounds_bytes);
    let count_bytes = vec![0u8; clusters * 4];
    let index_bytes = vec![0u8; clusters as usize * MAX_PER_CLUSTER as usize * 4];
    let counts_buffer = storage("cluster_counts", &count_bytes);
    let indices_buffer = storage("cluster_indices", &index_bytes);
    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cluster_params"), contents: &params_bytes,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("cluster_cull_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false, min_binding_size: None }, count: None },
            wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false, min_binding_size: None }, count: None },
            wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false, min_binding_size: None }, count: None },
            wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false, min_binding_size: None }, count: None },
            wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false, min_binding_size: None }, count: None },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("cluster_cull_pipeline_layout"),
        bind_group_layouts: &[Some(&bind_layout)], ..Default::default()
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("cluster_cull_shader"),
        source: wgpu::ShaderSource::Wgsl(CLUSTER_CULL_SHADER.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("cluster_cull_pipeline"), layout: Some(&pipeline_layout),
        module: &module, entry_point: Some("cs_main"),
        compilation_options: Default::default(), cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cluster_cull_bind"), layout: &bind_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: light_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: bounds_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: counts_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: indices_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: params_buffer.as_entire_binding() },
        ],
    });

    queue.write_buffer(&counts_buffer, 0, &count_bytes);
    queue.write_buffer(&indices_buffer, 0, &index_bytes);
    let dispatch_groups = clusters.div_ceil(WORKGROUP_SIZE as usize) as u32;
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("cluster_cull_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("cluster_cull_pass"), ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(dispatch_groups, 1, 1);
    }
    queue.submit(std::iter::once(encoder.finish()));

    Ok(ClusterCullBuffers {
        lights: light_buffer, bounds: bounds_buffer, counts: counts_buffer,
        indices: indices_buffer, params: params_buffer, clusters, dispatch_groups,
        count_bytes: count_bytes.len(), index_bytes: index_bytes.len(),
    })
}

/// Dispatch a cull and read its cluster lists back to the host.
pub fn cull_lights(
    device: &wgpu::Device, queue: &wgpu::Queue,
    grid: &ClusterGrid, lights: &[PointLight],
) -> Result<GpuClusterAssignment> {
    let buffers = prepare_and_dispatch(device, queue, grid, lights)?;
    let readback = |label: &'static str, size: u64| -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label), size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    let count_read = readback("cluster_counts_read", buffers.count_bytes as u64);
    let index_read = readback("cluster_indices_read", buffers.index_bytes as u64);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("cluster_cull_readback_encoder"),
    });
    encoder.copy_buffer_to_buffer(&buffers.counts, 0, &count_read, 0, buffers.count_bytes as u64);
    encoder.copy_buffer_to_buffer(&buffers.indices, 0, &index_read, 0, buffers.index_bytes as u64);
    queue.submit(std::iter::once(encoder.finish()));

    let (count_sender, count_receiver) = std::sync::mpsc::channel();
    count_read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = count_sender.send(result);
    });
    let (index_sender, index_receiver) = std::sync::mpsc::channel();
    index_read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = index_sender.send(result);
    });
    loop {
        device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map_err(|error| KeystoneError::invalid(format!("GPU compute poll failed: {error}")))?;
        if let Ok(result) = count_receiver.try_recv() {
            result.map_err(|_| KeystoneError::invalid("GPU cluster count readback failed"))?;
            break;
        }
    }
    loop {
        device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map_err(|error| KeystoneError::invalid(format!("GPU compute poll failed: {error}")))?;
        if let Ok(result) = index_receiver.try_recv() {
            result.map_err(|_| KeystoneError::invalid("GPU cluster index readback failed"))?;
            break;
        }
    }

    let mut lists = Vec::with_capacity(buffers.clusters);
    {
        let counts = count_read.get_mapped_range(..)
            .map_err(|_| KeystoneError::invalid("GPU cluster count map failed"))?;
        let indices = index_read.get_mapped_range(..)
            .map_err(|_| KeystoneError::invalid("GPU cluster index map failed"))?;
        for cluster in 0..buffers.clusters {
            let count = (read_u32(&counts, cluster) as usize).min(MAX_PER_CLUSTER as usize);
            let mut list = Vec::with_capacity(count);
            for slot in 0..count {
                list.push(read_u32(&indices, cluster * MAX_PER_CLUSTER as usize + slot));
            }
            lists.push(list);
        }
    }
    count_read.unmap();
    index_read.unmap();
    Ok(GpuClusterAssignment {
        lists, clusters: buffers.clusters, workgroup_size: WORKGROUP_SIZE,
        dispatch_groups: buffers.dispatch_groups, max_per_cluster: MAX_PER_CLUSTER,
    })
}
