//! Opt-in GPU device tier (`--features gpu`).
//!
//! The default engine remains headless and deterministic. This module defines
//! the pluggable device boundary and ships a software implementation; a real
//! wgpu backend can implement [`GpuDevice`] without changing engine code. No
//! GPU dependency is compiled unless the `gpu` feature is enabled.

use crate::error::{KeystoneError, Result};
#[cfg(feature = "gpu")]
use crate::geometry::MAX_SKIN_INFLUENCES;
#[cfg(feature = "gpu")]
use crate::math3d::{Mat4, Vec3};
#[cfg(feature = "gpu")]
use crate::scene::Node;
#[cfg(feature = "gpu")]
use wgpu::util::DeviceExt;
use serde_json::{json, Value};

macro_rules! timed_render_pass {
    ($device:expr, $encoder:expr, { $($field:tt)* }) => {{
        let descriptor = wgpu::RenderPassDescriptor { $($field)* };
        let mut pass = $encoder.begin_render_pass(&descriptor);
        $device.stamp_gpu_begin(&mut pass);
        pass
    }};
}

/// Backend kind reported by a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBackend {
    /// Deterministic CPU fallback, always available.
    Software,
    /// Native GPU device (a future wgpu-backed implementation).
    Native,
}

impl GpuBackend {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Software => "software", Self::Native => "native" }
    }
}

/// A render pipeline description passed to the device.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineDesc {
    pub name: String,
    pub vertex_entry: String,
    pub fragment_entry: String,
}

impl PipelineDesc {
    pub fn new(name: &str, vertex_entry: &str, fragment_entry: &str) -> Result<Self> {
        if name.trim().is_empty() || vertex_entry.trim().is_empty() || fragment_entry.trim().is_empty() {
            return Err(KeystoneError::invalid("pipeline descriptors need non-blank names and entry points"));
        }
        Ok(Self {
            name: name.to_string(), vertex_entry: vertex_entry.to_string(),
            fragment_entry: fragment_entry.to_string(),
        })
    }
}

/// A handle returned when a pipeline is compiled.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineHandle {
    pub id: u64,
    pub backend: GpuBackend,
}

/// Device information reported by enumeration.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    pub backend: GpuBackend,
}

/// Pluggable rendering device.
pub trait GpuDevice {
    fn info(&self) -> &DeviceInfo;
    fn create_pipeline(&mut self, desc: &PipelineDesc) -> Result<PipelineHandle>;
}

/// Software implementation: compiles descriptors deterministically and routes
/// drawing through the existing `render` module.
#[derive(Debug, Clone)]
pub struct SoftwareGpuDevice {
    info: DeviceInfo,
    next_id: u64,
}

impl Default for SoftwareGpuDevice {
    fn default() -> Self {
        Self {
            info: DeviceInfo { name: "Keystone Software Rasterizer".to_string(), backend: GpuBackend::Software },
            next_id: 0,
        }
    }
}

impl GpuDevice for SoftwareGpuDevice {
    fn info(&self) -> &DeviceInfo { &self.info }

    fn create_pipeline(&mut self, _desc: &PipelineDesc) -> Result<PipelineHandle> {
        // The software backend needs no compiled shader; descriptors are
        // validated by `PipelineDesc::new` before reaching the device.
        self.next_id += 1;
        Ok(PipelineHandle { id: self.next_id, backend: GpuBackend::Software })
    }
}

/// Enumerate available devices. The software device is always present, so the
/// tier works on machines without a GPU driver.
pub fn enumerate() -> Vec<DeviceInfo> {
    vec![SoftwareGpuDevice::default().info().clone()]
}

/// Small, deterministic fingerprint for cache keys (FNV-1a). No I/O.
#[cfg(feature = "gpu")]
fn stable_hash<T: Copy>(values: &[T]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytemuck_cast(values) {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(feature = "gpu")]
#[derive(Debug, Clone, PartialEq, Eq)]
struct MeshKey { vertices: usize, indices: usize, hash: u64 }

#[cfg(feature = "gpu")]
impl MeshKey {
    fn of(mesh: &crate::geometry::MeshData) -> Self {
        let interleaved = mesh.interleaved();
        let head = &interleaved[..interleaved.len().min(256)];
        let tail = &interleaved[interleaved.len().saturating_sub(256)..];
        let indices: Vec<u32> = mesh.indices.iter().map(|&index| index as u32).collect();
        let index_head = &indices[..indices.len().min(64)];
        let hash = stable_hash(&interleaved.len().to_le_bytes())
            ^ stable_hash(head) ^ stable_hash(tail)
            ^ stable_hash(&indices.len().to_le_bytes()) ^ stable_hash(bytemuck_cast(index_head));
        Self { vertices: mesh.vertex_count(), indices: indices.len(), hash }
    }
}

#[cfg(feature = "gpu")]
#[derive(Debug, Clone, PartialEq, Eq)]
struct TextureKey { width: u32, height: u32, hash: u64 }

#[cfg(feature = "gpu")]
impl TextureKey {
    fn of(texture: &crate::texture::TextureData) -> Self {
        let hash = stable_hash(&texture.rgba)
            ^ stable_hash(&texture.width.to_le_bytes())
            ^ stable_hash(&texture.height.to_le_bytes());
        Self { width: texture.width as u32, height: texture.height as u32, hash }
    }
}

#[cfg(feature = "gpu")]
#[derive(Debug, Clone, PartialEq, Eq)]
struct GeometryKey { vertices: usize, indices: usize, hash: u64 }

/// Offscreen render targets cached by size. Recreated only on a resolution
/// change, never per frame.
#[cfg(feature = "gpu")]
#[derive(Clone)]
struct TargetCache {
    width: u32,
    height: u32,
    color: wgpu::Texture,
    /// Kept as an explicit lifetime anchor for `depth_view` (and for reuse if
    /// a pass needs the attachment directly); never written by Rust code.
    #[allow(dead_code)]
    depth: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

#[cfg(feature = "gpu")]
impl TargetCache {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_cached_color"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_cached_depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24Plus,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        Self { width, height, color, depth, color_view, depth_view }
    }

    fn matches(&self, width: u32, height: u32) -> bool {
        self.width == width && self.height == height
    }
}

/// Persistent resources for the instanced draw. Shader, pipeline, bind group,
/// geometry buffers and render targets are created once; only the uniform and
/// instance buffers are written per frame with `queue.write_buffer`.
#[cfg(feature = "gpu")]
struct InstancedCache {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    index_count: u32,
    mesh_key: MeshKey,
    targets: TargetCache,
}

/// Persistent resources for the textured content scene.
#[cfg(feature = "gpu")]
struct ContentCache {
    pipeline: wgpu::RenderPipeline,
    transparent_pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
    /// Lifetime anchors for the cached bind group. The bind group keeps Arc
    /// references, but retaining them here makes ownership explicit.
    #[allow(dead_code)]
    texture: wgpu::Texture,
    #[allow(dead_code)]
    texture_view: wgpu::TextureView,
    #[allow(dead_code)]
    sampler: wgpu::Sampler,
    texture_key: TextureKey,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    transparent_vertex_buffer: wgpu::Buffer,
    transparent_index_buffer: wgpu::Buffer,
    transparent_index_count: u32,
    geometry_key: GeometryKey,
    targets: TargetCache,
}

/// Observable cache counters. Pure data; the shell increments them when it
/// builds or reuses a resource. Tests assert hits to prove resources persist.
#[cfg(feature = "gpu")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpuCacheStats {
    pub pipeline_builds: u64,
    pub pipeline_hits: u64,
    pub target_builds: u64,
    pub target_hits: u64,
    pub geometry_builds: u64,
    pub geometry_hits: u64,
    /// `_culled` calls where the adaptive decision ran the full cull.
    pub cull_decisions_yes: u64,
    /// `_culled` calls where the decision skipped the cull and drew all instances.
    pub cull_decisions_no: u64,
    /// Readback buffers allocated (one per growing resolution).
    pub readback_builds: u64,
    /// Readbacks that reused the cached single COPY_DST | MAP_READ buffer.
    pub readback_reuses: u64,
}

#[cfg(feature = "gpu")]
impl GpuCacheStats {
    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "pipeline_builds": self.pipeline_builds,
            "pipeline_hits": self.pipeline_hits,
            "target_builds": self.target_builds,
            "target_hits": self.target_hits,
            "geometry_builds": self.geometry_builds,
            "geometry_hits": self.geometry_hits,
            "cull_decisions_yes": self.cull_decisions_yes,
            "cull_decisions_no": self.cull_decisions_no,
            "readback_builds": self.readback_builds,
            "readback_reuses": self.readback_reuses,
        })
    }
}

#[cfg(feature = "gpu")]
#[derive(Clone)]
struct GeometryEntry {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
}

#[cfg(feature = "gpu")]
#[derive(Clone)]
struct PipelineBundle {
    pipeline: wgpu::RenderPipeline,
    transparent_pipeline: wgpu::RenderPipeline,
    /// Lifetime anchor for the bind group; the pipeline owns the same layout.
    #[allow(dead_code)]
    bind_layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

#[cfg(feature = "gpu")]
#[derive(Clone)]
struct SkinnedCache {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    bones: wgpu::Buffer,
}

#[cfg(feature = "gpu")]
#[derive(Clone)]
struct ShadowCache {
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_uniform: wgpu::Buffer,
    shadow_bind: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    lit_pipelines: [wgpu::RenderPipeline; 2],
    lit_transparent_pipelines: [wgpu::RenderPipeline; 2],
    lit_uniform: wgpu::Buffer,
    lit_bind: wgpu::BindGroup,
    capacity: usize,
}

#[cfg(feature = "gpu")]
#[derive(Default)]
struct RenderCache {
    instanced: Option<InstancedCache>,
    content: Option<ContentCache>,
    triangle_pipeline: Option<wgpu::RenderPipeline>,
    shared_targets: std::collections::HashMap<(u32, u32), TargetCache>,
    bundles: std::collections::HashMap<&'static str, PipelineBundle>,
    skinned: Option<SkinnedCache>,
    shadow: Option<ShadowCache>,
    geometry: std::collections::HashMap<u64, GeometryEntry>,
    stats: GpuCacheStats,
}

/// A single, growing COPY_DST | MAP_READ buffer reused by every readback.
///
/// This lives behind its own lock, never inside `RenderCache`: callers such as
/// `render_content_scene` hold the `self.cache` guard across `read_texture_rgba`,
/// so re-locking `self.cache` there would deadlock (`Mutex` is not reentrant).
#[cfg(feature = "gpu")]
struct ReadbackCache {
    buffer: Option<wgpu::Buffer>,
    builds: u64,
    reuses: u64,
}

#[cfg(feature = "gpu")]
struct TimestampScope {
    query_set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    began: std::sync::atomic::AtomicBool,
    ended: std::sync::atomic::AtomicBool,
}

/// A real offscreen GPU device powered by wgpu (feature `gpu`).
#[cfg(feature = "gpu")]
pub struct WgpuDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: DeviceInfo,
    pipelines: Vec<wgpu::RenderPipeline>,
    cache: std::sync::Mutex<RenderCache>,
    readback: std::sync::Mutex<ReadbackCache>,
    timestamp: std::sync::Mutex<Option<std::sync::Arc<TimestampScope>>>,
}

#[cfg(feature = "gpu")]
impl WgpuDevice {
    /// Create a device, or return `None` when no adapter is available.
    pub fn new() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        })).ok()?;
        let name = adapter.get_info().name;
        // Timestamp queries let callers measure GPU execution time without a
        // host-side wall clock that includes synchronous readback and polling.
        let timestamp = adapter.features()
            & (wgpu::Features::TIMESTAMP_QUERY
               | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
               | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: timestamp,
            ..Default::default()
        })).ok()?;
        Some(Self {
            device, queue,
            info: DeviceInfo { name, backend: GpuBackend::Native },
            pipelines: Vec::new(),
            cache: std::sync::Mutex::new(RenderCache::default()),
            readback: std::sync::Mutex::new(ReadbackCache {
                buffer: None, builds: 0, reuses: 0,
            }),
            timestamp: std::sync::Mutex::new(None),
        })
    }

    /// Pure snapshot of persistent-resource reuse counters. The readback
    /// counters come from the dedicated lock, so no `self.cache` guard is held
    /// while reading them (and the lock order stays cache -> readback only).
    pub fn cache_stats(&self) -> GpuCacheStats {
        let mut stats = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).stats;
        let readback = self.readback.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        stats.readback_builds = readback.builds;
        stats.readback_reuses = readback.reuses;
        stats
    }

    /// Fetch (or build) a complete pipeline bundle by stable key. Every wgpu
    /// handle is a cloneable Arc, so callers can drop the lock immediately.
    #[allow(clippy::too_many_arguments)]
    fn pipeline_bundle(
        &self,
        key: &'static str,
        wgsl: &'static str,
        entries: &[wgpu::BindGroupLayoutEntry],
        stride: u64,
        attributes: Vec<wgpu::VertexAttribute>,
        uniform_size: u64,
        bind_size: Option<u64>,
        depth: bool,
        fragment_entry: Option<&'static str>,
    ) -> PipelineBundle {
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(bundle) = cache.bundles.get(key).cloned() {
            if bundle.uniform.size() >= uniform_size {
                cache.stats.pipeline_hits += 1;
                return bundle;
            }
            // A larger node list needs a bigger dynamic-offset uniform slab.
        }
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(key), source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        let bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(key), entries,
        });
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(key), bind_group_layouts: &[Some(&bind_layout)], immediate_size: 0,
        });
        let opaque_targets = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let transparent_targets = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let make_pipeline = |label: &'static str, targets: &[Option<wgpu::ColorTargetState>], depth_write: bool| {
            let fragment = fragment_entry.map(|entry| wgpu::FragmentState {
                module: &shader, entry_point: Some(entry),
                targets, compilation_options: Default::default(),
            });
            self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label), layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader, entry_point: Some("vs_main"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride, step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    })], compilation_options: Default::default(),
                },
                fragment,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus, depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
            })
        };
        let pipeline = make_pipeline(key, &opaque_targets, true);
        let transparent_pipeline = make_pipeline("keystone_transparent", &transparent_targets, false);
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(key), size: uniform_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let resource = match bind_size {
            Some(size) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &uniform, offset: 0, size: std::num::NonZeroU64::new(size),
            }),
            None => uniform.as_entire_binding(),
        };
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(key), layout: &bind_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource }],
        });
        let bundle = PipelineBundle { pipeline, transparent_pipeline, bind_layout, uniform, bind_group };
        cache.bundles.insert(key, bundle.clone());
        cache.stats.pipeline_builds += 1;
        bundle
    }

    /// Fetch (or build) the skinned pipeline together with its uniform and
    /// bone-palette storage buffer. Bone data changes per frame via write_buffer.
    fn skinned_resources(&self, bone_bytes: &[u8]) -> SkinnedCache {
        use wgpu::util::DeviceExt;
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = cache.skinned.clone() {
            if entry.bones.size() as usize >= bone_bytes.len() {
                cache.stats.pipeline_hits += 1;
                return entry;
            }
        }
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_skinned"), source: wgpu::ShaderSource::Wgsl(SKINNED_SHADER.into()),
        });
        let bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_skinned_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false,
                        min_binding_size: None,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None,
                    }, count: None,
                },
            ],
        });
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_skinned_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_layout)], immediate_size: 0,
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_skinned_pipeline"), layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 76, step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32x4, offset: 44, shader_location: 2 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 60, shader_location: 3 },
                    ],
                })], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus, depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_skinned_uniform"), size: 256,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bones = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_skinned_bones"), contents: bone_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_skinned_bind"), layout: &bind_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: bones.as_entire_binding() },
            ],
        });
        let entry = SkinnedCache { pipeline, bind_group, uniform, bones };
        cache.skinned = Some(entry.clone());
        cache.stats.pipeline_builds += 1;
        entry
    }

    /// Fetch (or build) geometry buffers keyed by a fingerprint of their bytes.
    fn cached_geometry(&self, key: u64, vertices: &[u8], indices: &[u32]) -> GeometryEntry {
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = cache.geometry.get(&key).cloned() {
            cache.stats.geometry_hits += 1;
            return entry;
        }
        use wgpu::util::DeviceExt;
        let vertex = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cached_geometry_vertices"), contents: vertices,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cached_geometry_indices"), contents: bytemuck_cast(indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let entry = GeometryEntry { vertex, index, index_count: indices.len() as u32 };
        cache.geometry.insert(key, entry.clone());
        cache.stats.geometry_builds += 1;
        entry
    }

    /// Fetch (or build) a same-size offscreen target shared by the simpler
    /// render paths. All wgpu handles are cloneable Arc wrappers.
    fn shared_target(&self, width: u32, height: u32) -> TargetCache {
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(target) = cache.shared_targets.get(&(width, height)).cloned() {
            cache.stats.target_hits += 1;
            return target;
        }
        let target = TargetCache::new(&self.device, width, height);
        cache.shared_targets.insert((width, height), target.clone());
        cache.stats.target_builds += 1;
        target
    }

    /// Fetch (or build) both shadow passes' resources. The two lit variants
    /// (hard / 3x3 PCF) are built together so switching `soft` never rebuilds a
    /// pipeline. Per-node matrices are written into persistent uniform slabs.
    fn shadow_resources(&self, capacity: usize) -> ShadowCache {
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = cache.shadow.clone() {
            if entry.capacity >= capacity {
                cache.stats.pipeline_hits += 1;
                return entry;
            }
        }
        let attributes = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        ];

        // Pass 1: depth-only shadow map from the light.
        let shadow_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_shadow"), source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()),
        });
        let shadow_bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_shadow_uniform_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(256),
                }, count: None,
            }],
        });
        let shadow_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_shadow_layout"),
            bind_group_layouts: &[Some(&shadow_bind_layout)], immediate_size: 0,
        });
        let shadow_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_shadow_pipeline"), layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes,
                })], compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let shadow_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_shadow_map"),
            size: wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_shadow_uniform"), size: (256 * capacity) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_shadow_bind"), layout: &shadow_bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &shadow_uniform, offset: 0,
                    size: std::num::NonZeroU64::new(256),
                }),
            }],
        });

        // Pass 2: the two lit pipelines sampling the shadow map.
        let lit_bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_lit_shadow_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                        min_binding_size: std::num::NonZeroU64::new(256),
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison), count: None,
                },
            ],
        });
        let lit_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_lit_shadow_pipeline_layout"),
            bind_group_layouts: &[Some(&lit_bind_layout)], immediate_size: 0,
        });
        let opaque_targets = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let transparent_targets = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let make_lit_pipeline = |source: &'static str, targets: &[Option<wgpu::ColorTargetState>], depth_write: bool| {
            let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("keystone_lit_shadow"), source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("keystone_lit_shadow_pipeline"), layout: Some(&lit_layout),
                vertex: wgpu::VertexState {
                    module: &shader, entry_point: Some("vs_main"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes,
                    })], compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader, entry_point: Some("fs_main"),
                    targets, compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus, depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
            })
        };
        let lit_pipelines = [LIT_SHADOW_SHADER, LIT_SHADOW_SOFT_SHADER]
            .map(|source| make_lit_pipeline(source, &opaque_targets, true));
        let lit_transparent_pipelines = [LIT_SHADOW_SHADER, LIT_SHADOW_SOFT_SHADER]
            .map(|source| make_lit_pipeline(source, &transparent_targets, false));
        let lit_uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_lit_shadow_uniform"), size: (256 * capacity) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("keystone_shadow_sampler"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Nearest, min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let lit_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_lit_shadow_bind"), layout: &lit_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &lit_uniform, offset: 0, size: std::num::NonZeroU64::new(256),
                    }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let entry = ShadowCache {
            shadow_pipeline, shadow_uniform, shadow_bind, shadow_view,
            lit_pipelines, lit_transparent_pipelines, lit_uniform, lit_bind, capacity,
        };
        cache.shadow = Some(entry.clone());
        cache.stats.pipeline_builds += 1;
        entry
    }

    /// Render authored scene meshes with lighting and an optional shadow map.
    /// Both passes use persistent pipelines, maps, bind groups and geometry;
    /// only the per-node uniform slabs are rewritten.
    pub fn render_scene_shadowed(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        light: crate::scene::DirectionalLight,
        ambient: crate::math3d::Vec3,
        shadows: bool, soft: bool,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let direction = light.direction.normalized();
        let intensity = if light.intensity.is_finite() { light.intensity } else { 1.0 };
        let eye = direction * -10.0;
        let light_view = crate::math3d::Mat4::look_at(
            eye, crate::math3d::Vec3::ZERO, crate::math3d::Vec3::UP)?;
        let light_projection = webgpu_orthographic(-10.0, 10.0, -10.0, 10.0, 0.1, 40.0)?;
        let light_vp = light_projection * light_view;
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let (opaque, transparent) = Self::partition_scene_nodes(nodes, camera.position)?;
        let resources = self.shadow_resources(nodes.len().max(1));
        let target = self.shared_target(width, height);

        // Pass 1: depth-only shadow map from the light.
        let mut shadow_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_shadow_encoder"),
        });
        {
            let mut pass = shadow_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &resources.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&resources.shadow_pipeline);
            for (slot_index, node) in opaque.iter().copied().enumerate() {
                if !node.visible { continue; }
                let Some(mesh) = &node.mesh else { continue; };
                let world = node.world_matrix(crate::math3d::Mat4::identity())?;
                let mvp = light_vp * world;
                let mut data = [0f32; 16];
                for (slot, value) in mvp.m.iter().enumerate() { data[slot] = *value as f32; }
                let offset = (slot_index * 256) as u64;
                self.queue.write_buffer(&resources.shadow_uniform, offset, bytemuck_cast(&data));
                pass.set_bind_group(0, &resources.shadow_bind, &[(offset as u32)]);
                let vertices = Self::interleaved_vertices(mesh);
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
            }
        }
        self.queue.submit(std::iter::once(shadow_encoder.finish()));

        // Pass 2: lit scene sampling the shadow map.
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_lit_shadow_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_lit_shadow_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&resources.lit_pipelines[usize::from(soft)]);
            let draw_node = |pass: &mut wgpu::RenderPass<'_>, node: &Node, slot: usize| -> Result<()> {
                let mesh = node.mesh.as_ref().ok_or_else(|| {
                    KeystoneError::invalid("shadowed draw requires a mesh")
                })?;
                let world = node.world_matrix(Mat4::identity())?;
                let mvp = view_projection * world;
                let mut uniform = [0f32; 64];
                for (slot, value) in mvp.m.iter().enumerate() { uniform[slot] = *value as f32; }
                for (slot, value) in light_vp.m.iter().enumerate() { uniform[16 + slot] = *value as f32; }
                for (slot, value) in world.m.iter().enumerate() { uniform[32 + slot] = *value as f32; }
                let (color, opacity) = node.material.map(|material| (material.color, material.opacity))
                    .unwrap_or((Vec3::new(0.8, 0.8, 0.85), 1.0));
                uniform[48..52].copy_from_slice(&[color.x as f32, color.y as f32, color.z as f32, opacity as f32]);
                uniform[52..56].copy_from_slice(&[
                    direction.x as f32, direction.y as f32, direction.z as f32, intensity as f32,
                ]);
                uniform[56..60].copy_from_slice(&[
                    ambient.x as f32, ambient.y as f32, ambient.z as f32,
                    if shadows { 1.0 } else { 0.0 },
                ]);
                let offset = (slot * 256) as u64;
                self.queue.write_buffer(&resources.lit_uniform, offset, bytemuck_cast(&uniform));
                pass.set_bind_group(0, &resources.lit_bind, &[(offset as u32)]);

                let vertices = Self::interleaved_vertices(mesh);
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
                Ok(())
            };
            let opaque_len = opaque.len();
            for (slot, node) in opaque.into_iter().enumerate() {
                draw_node(&mut pass, node, slot)?;
            }
            pass.set_pipeline(&resources.lit_transparent_pipelines[usize::from(soft)]);
            for (slot, node) in transparent.into_iter().enumerate() {
                draw_node(&mut pass, node, opaque_len + slot)?;
            }
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Render the scene on the GPU, then apply deterministic cascade-aware
    /// depth and SSAO post-processing to the readback frame. The cascade light
    /// matrices come from the same core used by the headless frame graph.
    #[cfg(feature = "gpu")]
    pub fn render_scene_deferred(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        light: crate::scene::DirectionalLight,
        ambient: crate::math3d::Vec3,
        settings: &crate::deferred_render::DeferredSettings,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use crate::math3d::Mat4;
        let base = self.render_scene_shadowed(
            nodes, camera, light, ambient, true, false, width, height)?;
        let (w, h) = (width as usize, height as usize);
        let mut frame = crate::render::Framebuffer::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let source = (y * w + x) * 3;
                frame.set_pixel(x, y, [base[source], base[source + 1], base[source + 2]]);
            }
        }
        let cascade_matrices = settings.cascades.light_matrices(
            crate::math3d::Vec3::ZERO, light.direction)?;
        for node in nodes {
            let position = node.world_matrix(Mat4::identity())?.transform_point(node.transform.position)?;
            let distance = (position - camera.position).length();
            let cascade = settings.cascades.cascade_for(distance);
            let clip = cascade_matrices[cascade].transform_point(position)?;
            let px = ((clip.x + 1.0) * 0.5 * w as f64).round().clamp(0.0, w as f64 - 1.0) as usize;
            let py = ((clip.y + 1.0) * 0.5 * h as f64).round().clamp(0.0, h as f64 - 1.0) as usize;
            frame.set_depth(px, py, distance);
        }
        crate::deferred_render::apply_ssao(&mut frame, &settings.ssao)?;
        let mut out = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let pixel = frame.pixel(x, y);
                let destination = (y * w + x) * 3;
                out[destination..destination + 3].copy_from_slice(&pixel);
            }
        }
        Ok(out)
    }


    /// Geometry pass into two colour targets plus depth, followed by a
    /// fullscreen deferred lighting pass over those targets. Opaque meshes
    /// only; transparent forward draws remain a separate path.
    #[cfg(feature = "gpu")]
    /// Render opaque geometry into reusable G-buffer textures.
    #[cfg(feature = "gpu")]
    fn gbuffer_geometry(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        width: u32, height: u32,
    ) -> Result<(wgpu::Texture, wgpu::Texture, wgpu::Texture)> {
        use crate::math3d::Mat4;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let device = &self.device;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let colour_texture = |label: &'static str, copy: bool| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
            usage: if copy {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
            },
            view_formats: &[],
        });
        let albedo = colour_texture("keystone_gbuffer_albedo", false);
        let normal = colour_texture("keystone_gbuffer_normal", false);
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_gbuffer_depth"), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let albedo_view = albedo.create_view(&wgpu::TextureViewDescriptor::default());
        let normal_view = normal.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let geometry_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_gbuffer"), source: wgpu::ShaderSource::Wgsl(GBUFFER_SHADER.into()),
        });
        let geometry_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_gbuffer_uniform_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(256),
                }, count: None,
            }],
        });
        let geometry_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_gbuffer_layout"),
            bind_group_layouts: &[Some(&geometry_layout)], immediate_size: 0,
        });
        let attributes = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        ];
        let geometry_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_gbuffer_pipeline"), layout: Some(&geometry_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &geometry_shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes,
                })], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &geometry_shader, entry_point: Some("fs_main"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let geometry_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_gbuffer_uniform"), size: (256 * nodes.len().max(1)) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let geometry_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_gbuffer_bind"), layout: &geometry_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &geometry_uniform, offset: 0, size: std::num::NonZeroU64::new(256),
                }),
            }],
        });

        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let (opaque, _) = Self::partition_scene_nodes(nodes, camera.position)?;
        let mut geometry_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_gbuffer_encoder"),
        });
        {
            let zero = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
            let mut pass = geometry_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_gbuffer_pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &albedo_view, depth_slice: None, resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(zero), store: wgpu::StoreOp::Store },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &normal_view, depth_slice: None, resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(zero), store: wgpu::StoreOp::Store },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&geometry_pipeline);
            for (slot, node) in opaque.iter().copied().enumerate() {
                if !node.visible { continue; }
                let Some(mesh) = &node.mesh else { continue; };
                let world = node.world_matrix(Mat4::identity())?;
                let mvp = view_projection * world;
                let mut uniform = [0f32; 64];
                for (index, value) in mvp.m.iter().enumerate() { uniform[index] = *value as f32; }
                for (index, value) in world.m.iter().enumerate() { uniform[16 + index] = *value as f32; }
                let colour = node.material.map(|m| m.color).unwrap_or(crate::math3d::Vec3::ONE);
                uniform[32..36].copy_from_slice(&[colour.x as f32, colour.y as f32, colour.z as f32, 1.0]);
                let offset = (slot * 256) as u64;
                self.queue.write_buffer(&geometry_uniform, offset, bytemuck_cast(&uniform));
                pass.set_bind_group(0, &geometry_bind, &[(offset as u32)]);
                let vertices = Self::interleaved_vertices(mesh);
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
            }
        }
        self.queue.submit(std::iter::once(geometry_encoder.finish()));
        Ok((albedo, normal, depth))
    }

    pub fn render_scene_gbuffer(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        lights: &[crate::scene::DirectionalLight],
        ambient: crate::math3d::Vec3,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        let device = &self.device;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let (albedo, normal, depth) = self.gbuffer_geometry(nodes, camera, width, height)?;
        let albedo_view = albedo.create_view(&wgpu::TextureViewDescriptor::default());
        let normal_view = normal.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let final_colour = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_deferred_final"), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let final_view = final_colour.create_view(&wgpu::TextureViewDescriptor::default());

        let lighting_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_gbuffer_lighting"),
            source: wgpu::ShaderSource::Wgsl(GBUFFER_LIGHTING_SHADER.into()),
        });
        let lighting_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_gbuffer_lighting_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(256),
                    }, count: None,
                },
            ],
        });
        let lighting_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_gbuffer_lighting_pipeline_layout"),
            bind_group_layouts: &[Some(&lighting_layout)], immediate_size: 0,
        });
        let lighting_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_gbuffer_lighting_pipeline"), layout: Some(&lighting_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &lighting_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &lighting_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None, multisample: wgpu::MultisampleState::default(),
            multiview_mask: None, cache: None,
        });
        let mut lighting_data = [0f32; 64];
        for (index, light) in lights.iter().take(4).enumerate() {
            let direction = light.direction.normalized();
            lighting_data[index * 4..index * 4 + 4].copy_from_slice(&[
                direction.x as f32, direction.y as f32, direction.z as f32, light.intensity as f32,
            ]);
            lighting_data[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&[
                light.color.x as f32, light.color.y as f32, light.color.z as f32, 0.0,
            ]);
        }
        lighting_data[32..36].copy_from_slice(&[
            ambient.x as f32, ambient.y as f32, ambient.z as f32, 0.0,
        ]);
        lighting_data[36..40].copy_from_slice(&[width as f32, height as f32, 0.0, 0.0]);
        let lighting_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_gbuffer_lighting_uniform"), size: 256,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&lighting_uniform, 0, bytemuck_cast(&lighting_data));
        let lighting_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_gbuffer_lighting_bind"), layout: &lighting_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&albedo_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&normal_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&depth_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &lighting_uniform, offset: 0, size: std::num::NonZeroU64::new(256),
                }) },
            ],
        });
        let mut lighting_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_gbuffer_lighting_encoder"),
        });
        {
            let mut pass = lighting_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_gbuffer_lighting_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &final_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&lighting_pipeline);
            pass.set_bind_group(0, &lighting_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(lighting_encoder.finish()));
        self.read_texture_rgba(&final_colour, width, height)
    }


    /// Opaque base plus weighted-blended OIT for transparent meshes: two MRT
    /// targets accumulate colour and revealage, then a fullscreen pass resolves
    /// them over the opaque frame. Deterministic for identical inputs.
    #[cfg(feature = "gpu")]
    pub fn render_scene_oit(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        lights: &[crate::scene::DirectionalLight],
        ambient: crate::math3d::Vec3,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use crate::math3d::Mat4;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let light = lights.first().copied().unwrap_or_default();
        let base = self.render_scene_shadowed(
            nodes, camera, light, ambient, true, false, width, height)?;
        let (w, h) = (width as usize, height as usize);
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let device = &self.device;

        let row_bytes = ((width * 4 + 255) / 256) * 256;
        let mut padded = vec![0u8; (row_bytes * height) as usize];
        for y in 0..h {
            for x in 0..w {
                let source = (y * w + x) * 3;
                let destination = y * row_bytes as usize + x * 4;
                padded[destination..destination + 4]
                    .copy_from_slice(&[base[source], base[source + 1], base[source + 2], 255]);
            }
        }
        let base_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_oit_base"), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &base_texture, mip_level: 0, origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout {
                offset: 0, bytes_per_row: Some(row_bytes), rows_per_image: Some(height),
            },
            size,
        );
        let base_view = base_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let float_texture = |label: &'static str| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let accum = float_texture("keystone_oit_accum");
        let reveal = float_texture("keystone_oit_reveal");
        let final_colour = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_oit_final"), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let accum_view = accum.create_view(&wgpu::TextureViewDescriptor::default());
        let reveal_view = reveal.create_view(&wgpu::TextureViewDescriptor::default());
        let final_view = final_colour.create_view(&wgpu::TextureViewDescriptor::default());

        let accumulate_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_oit_accumulate"),
            source: wgpu::ShaderSource::Wgsl(OIT_ACCUMULATE_SHADER.into()),
        });
        let accumulate_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_oit_accumulate_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(256),
                }, count: None,
            }],
        });
        let accumulate_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_oit_accumulate_pipeline_layout"),
            bind_group_layouts: &[Some(&accumulate_layout)], immediate_size: 0,
        });
        let accumulate_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_oit_accumulate_pipeline"),
            layout: Some(&accumulate_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &accumulate_shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0,
                    }],
                })], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &accumulate_shader, entry_point: Some("fs_main"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::Src,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::Src,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None, multisample: wgpu::MultisampleState::default(),
            multiview_mask: None, cache: None,
        });
        let (_, transparent) = Self::partition_scene_nodes(nodes, camera.position)?;
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let capacity = transparent.len().max(1);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_oit_uniform"), size: (256 * capacity) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_oit_bind"), layout: &accumulate_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniform, offset: 0, size: std::num::NonZeroU64::new(256),
                }),
            }],
        });
        let tuning = crate::transparent_oit::OitConfig::default();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_oit_accumulate_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_oit_accumulate_pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &accum_view, depth_slice: None, resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &reveal_view, depth_slice: None, resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&accumulate_pipeline);
            for (slot, node) in transparent.iter().copied().enumerate() {
                if !node.visible { continue; }
                let Some(mesh) = &node.mesh else { continue; };
                let world = node.world_matrix(Mat4::identity())?;
                let mvp = view_projection * world;
                let mut data = [0f32; 64];
                for (index, value) in mvp.m.iter().enumerate() { data[index] = *value as f32; }
                let colour = node.material.map(|m| m.color).unwrap_or(crate::math3d::Vec3::ONE);
                let opacity = node.material.map(|m| m.opacity).unwrap_or(1.0);
                data[16..20].copy_from_slice(&[
                    colour.x as f32, colour.y as f32, colour.z as f32, opacity as f32,
                ]);
                data[20] = tuning.weight_scale as f32;
                data[21] = tuning.min_weight as f32;
                let offset = (slot * 256) as u64;
                self.queue.write_buffer(&uniform, offset, bytemuck_cast(&data));
                pass.set_bind_group(0, &bind, &[(offset as u32)]);
                let vertices = Self::interleaved_vertices(mesh);
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
            }
        }
        self.queue.submit(std::iter::once(encoder.finish()));

        let resolve_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_oit_resolve"),
            source: wgpu::ShaderSource::Wgsl(OIT_RESOLVE_SHADER.into()),
        });
        let resolve_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_oit_resolve_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(256),
                    }, count: None,
                },
            ],
        });
        let resolve_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_oit_resolve_pipeline_layout"),
            bind_group_layouts: &[Some(&resolve_layout)], immediate_size: 0,
        });
        let resolve_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_oit_resolve_pipeline"), layout: Some(&resolve_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &resolve_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &resolve_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None, multisample: wgpu::MultisampleState::default(),
            multiview_mask: None, cache: None,
        });
        let mut viewport = [0f32; 64];
        viewport[0..4].copy_from_slice(&[width as f32, height as f32, 0.0, 0.0]);
        let resolve_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_oit_resolve_uniform"), size: 256,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&resolve_uniform, 0, bytemuck_cast(&viewport));
        let resolve_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_oit_resolve_bind"), layout: &resolve_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&base_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&accum_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&reveal_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &resolve_uniform, offset: 0, size: std::num::NonZeroU64::new(256),
                }) },
            ],
        });
        let mut resolve_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_oit_resolve_encoder"),
        });
        {
            let mut pass = resolve_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_oit_resolve_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &final_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&resolve_pipeline);
            pass.set_bind_group(0, &resolve_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(resolve_encoder.finish()));
        self.read_texture_rgba(&final_colour, width, height)
    }


    /// Render the projected gizmo quads into an offscreen RGBA target.
    #[cfg(feature = "gpu")]
    pub fn render_editor_gizmos(
        &self, mesh: &crate::editor_gizmo_render::GizmoMesh,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("gizmo render dimensions must be positive"));
        }
        let device = &self.device;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_gizmo_target"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            let mut empty_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("keystone_gizmo_empty_encoder"),
            });
            {
                let _pass = empty_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("keystone_gizmo_empty_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view, depth_slice: None, resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
                });
            }
            self.queue.submit(std::iter::once(empty_encoder.finish()));
            return self.read_texture_rgba(&target, width, height);
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_gizmo"), source: wgpu::ShaderSource::Wgsl(GIZMO_SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_gizmo_pipeline"), layout: None,
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3, offset: 8, shader_location: 1,
                        },
                    ],
                })], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None, multisample: wgpu::MultisampleState::default(),
            multiview_mask: None, cache: None,
        });
        let mut data = Vec::with_capacity(mesh.vertices.len() * 5);
        for vertex in &mesh.vertices {
            data.push((2.0 * vertex.x / width as f64 - 1.0) as f32);
            data.push((1.0 - 2.0 * vertex.y / height as f64) as f32);
            data.push(vertex.color[0] as f32 / 255.0);
            data.push(vertex.color[1] as f32 / 255.0);
            data.push(vertex.color[2] as f32 / 255.0);
        }
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_gizmo_vertices"), size: (data.len() * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&vertex_buffer, 0, bytemuck_cast(&data));
        let index_data: Vec<u32> = mesh.indices.clone();
        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_gizmo_indices"), size: (index_data.len() * 4).max(4) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&index_buffer, 0, bytemuck_cast(&index_data));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_gizmo_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_gizmo_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            if !index_data.is_empty() { pass.draw_indexed(0..index_data.len() as u32, 0, 0..1); }
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target, width, height)
    }

    /// Render the retained-mode editor GUI overlay.
    #[cfg(feature = "gpu")]
    pub fn render_editor_gui(
        &self, frame: &crate::gui_widgets::GuiFrame, width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        self.render_editor_gizmos(&frame.mesh(), width, height)
    }

    /// Render a deferred frame, then apply clustered point-light and GI energy
    /// over the G-buffer result. Culling and probe sampling are deterministic,
    /// so identical inputs produce identical pixels.
    #[cfg(feature = "gpu")]
    /// Render a deferred frame entirely on the GPU: G-buffer geometry, a
    /// compute cull of clustered lights, then a WGSL fullscreen lighting pass
    /// that reads the G-buffer textures and cluster storage buffers directly.
    #[cfg(feature = "gpu")]
    pub fn render_clustered_scene(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        lights: &[crate::clustered_lighting::PointLight],
        probe_grid: &crate::lightmapping::ProbeGrid,
        atlas: &crate::lightmapping::LightmapAtlas,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use crate::clustered_lighting::ClusterGrid;
        use crate::math3d::Vec3;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let device = &self.device;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let (albedo, normal, depth) = self.gbuffer_geometry(nodes, camera, width, height)?;
        let albedo_view = albedo.create_view(&wgpu::TextureViewDescriptor::default());
        let normal_view = normal.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let final_colour = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_clustered_final"), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let final_view = final_colour.create_view(&wgpu::TextureViewDescriptor::default());

        let grid = ClusterGrid::new(Vec3::new(-10.0, -10.0, -10.0),
            Vec3::new(10.0, 10.0, 10.0), [4, 4, 4])?;
        let cull = crate::gpu_cluster_culling::prepare_and_dispatch(
            device, &self.queue, &grid, lights)?;

        let mut gi_bytes = Vec::with_capacity(16 * 16);
        for ty in 0..4u32 {
            for tx in 0..4u32 {
                let sample = Vec3::new((tx as f64 - 1.5) * 2.0, (ty as f64 - 1.5) * 2.0, 0.0);
                let irradiance = atlas.sample(probe_grid, sample).unwrap_or(Vec3::ZERO);
                for value in [irradiance.x, irradiance.y, irradiance.z, 0.0] {
                    gi_bytes.extend_from_slice(&(value as f32).to_le_bytes());
                }
            }
        }
        let gi_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_clustered_gi"), contents: &gi_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 256];
        for (index, value) in [width as f32, height as f32, 4.0, 4.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [0.2f32, 0.2, 0.25, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let maximum = crate::gpu_cluster_culling::MAX_PER_CLUSTER;
        for (index, value) in [lights.len() as u32, 64, maximum, 0].iter().enumerate() {
            params[32 + index * 4..32 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_clustered_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_clustered_lighting"),
            source: wgpu::ShaderSource::Wgsl(
                crate::clustered_lighting::CLUSTERED_LIGHTING_SHADER.into()),
        });
        let binding = |index: u32, visible: wgpu::ShaderStages,
            ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding: index, visibility: visible, ty, count: None,
        };
        let texture_binding = |index: u32| binding(index, wgpu::ShaderStages::FRAGMENT,
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
            });
        let storage_binding = |index: u32| binding(index, wgpu::ShaderStages::FRAGMENT,
            wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false, min_binding_size: None });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_clustered_lighting_layout"),
            entries: &[
                texture_binding(0), texture_binding(1),
                binding(2, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                binding(3, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(256) }),
                storage_binding(4), storage_binding(5), storage_binding(6), storage_binding(7),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_clustered_lighting_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_clustered_lighting_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None, multisample: wgpu::MultisampleState::default(),
            multiview_mask: None, cache: None,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_clustered_lighting_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&albedo_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&normal_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&depth_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Buffer(
                    wgpu::BufferBinding { buffer: &params_buffer, offset: 0,
                        size: std::num::NonZeroU64::new(256) }) },
                wgpu::BindGroupEntry { binding: 4, resource: cull.lights.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: cull.counts.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: cull.indices.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: gi_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_clustered_lighting_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_clustered_lighting_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &final_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&final_colour, width, height)
    }

    /// Cull lights into cluster lists with the wgpu compute pipeline.
    #[cfg(feature = "gpu")]
    pub fn cull_clusters_gpu(
        &self, grid: &crate::clustered_lighting::ClusterGrid,
        lights: &[crate::clustered_lighting::PointLight],
    ) -> Result<crate::clustered_lighting::GpuClusterAssignment> {
        crate::gpu_cluster_culling::cull_lights(&self.device, &self.queue, grid, lights)
    }

    /// Report the compute culling shape for the supplied grid and lights.
    #[cfg(feature = "gpu")]
    pub fn clustered_gpu_report(
        &self, grid: &crate::clustered_lighting::ClusterGrid,
        lights: &[crate::clustered_lighting::PointLight],
    ) -> Result<serde_json::Value> {
        Ok(self.cull_clusters_gpu(grid, lights)?.report())
    }

    /// Render a PBR frame lit by a captured reflection-probe cubemap.
    #[cfg(feature = "gpu")]
    pub fn render_scene_pbr_ibl(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        light: crate::scene::DirectionalLight,
        ambient: crate::math3d::Vec3,
        tone: crate::pbr::ToneMapping,
        exposure: f64,
        probe: &crate::reflection_probe::ReflectionProbe,
        cubemap: &crate::reflection_probe::CubeMap,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use crate::math3d::Mat4;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        if cubemap.size != probe.size || cubemap.faces.len() != 6 {
            return Err(KeystoneError::invalid("IBL cubemap must match the probe"));
        }
        let attributes = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        ];
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_pbr_ibl"),
            source: wgpu::ShaderSource::Wgsl(PBR_IBL_SHADER.into()),
        });
        let bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_pbr_ibl_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                        min_binding_size: std::num::NonZeroU64::new(512),
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube, multisampled: false,
                    }, count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None,
                },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_pbr_ibl_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_layout)], immediate_size: 0,
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_pbr_ibl_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes,
                })], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })], compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus, depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_pbr_ibl_uniform"),
            size: (512 * nodes.len().max(1)) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let size = probe.size as u32;
        let env_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_probe_cubemap"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 6 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (face, texels) in cubemap.faces.iter().enumerate() {
            let mut bytes = Vec::with_capacity(texels.len() * 4);
            for texel in texels {
                for channel in texel.iter().take(3) {
                    bytes.push(channel.round().clamp(0.0, 255.0) as u8);
                }
                bytes.push(255);
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &env_texture, mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: face as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0, bytes_per_row: Some(size * 4), rows_per_image: Some(size),
                },
                wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            );
        }
        let env_view = env_texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("keystone_probe_cubemap_view"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        let env_sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("keystone_probe_sampler"),
            mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_pbr_ibl_bind"), layout: &bind_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(
                    wgpu::BufferBinding { buffer: &uniform, offset: 0,
                        size: std::num::NonZeroU64::new(512) }) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&env_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&env_sampler) },
            ],
        });

        let target = self.shared_target(width, height);
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let (opaque, _) = Self::partition_scene_nodes(nodes, camera.position)?;
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_pbr_ibl_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_pbr_ibl_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            for (slot, node) in opaque.iter().copied().enumerate() {
                if !node.visible { continue; }
                let Some(mesh) = &node.mesh else { continue; };
                let world = node.world_matrix(Mat4::identity())?;
                let mvp = view_projection * world;
                let surface = node.material
                    .map(|material| crate::pbr::Surface::from_material(&material))
                    .transpose()?
                    .unwrap_or(crate::pbr::Surface::new(
                        crate::math3d::Vec3::new(0.8, 0.8, 0.85), 0.0, 0.7,
                        crate::math3d::Vec3::ZERO)?);
                let uniforms = crate::pbr::PbrUniforms::new(
                    surface, camera.position, light.direction * -1.0)?
                    .with_tone(tone, exposure)?;
                let mut packed = uniforms.pack();
                for (index, value) in mvp.m.iter().enumerate() { packed[index] = *value as f32; }
                for (index, value) in world.m.iter().enumerate() { packed[16 + index] = *value as f32; }
                packed[48] = light.color.x as f32;
                packed[49] = light.color.y as f32;
                packed[50] = light.color.z as f32;
                packed[52] = ambient.x as f32;
                packed[53] = ambient.y as f32;
                packed[54] = ambient.z as f32;
                packed[57] = 1.0;
                let offset = (slot * 512) as u64;
                self.queue.write_buffer(&uniform, offset, bytemuck_cast(&packed));
                pass.set_bind_group(0, &bind_group, &[(offset as u32)]);
                let vertices = Self::interleaved_vertices(mesh);
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
            }
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Sample a virtual texture through its feedback page table on the GPU.
    #[cfg(feature = "gpu")]
    pub fn render_virtual_texture(
        &self, texture: &crate::virtual_texture::VirtualTexture,
        cache: &crate::virtual_texture::PageCache,
        atlas: &crate::virtual_texture::VirtualTextureAtlas,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let device = &self.device;
        let (grid_x, grid_y) = texture.pages_per_axis(0);
        let mut table = Vec::with_capacity((grid_x * grid_y * 4) as usize);
        for y in 0..grid_y {
            for x in 0..grid_x {
                let key = crate::virtual_texture::PageKey { mip: 0, x, y };
                let slot = cache.slot(&key).unwrap_or(0);
                for value in [slot, x, y, 0] { table.extend_from_slice(&value.to_le_bytes()); }
            }
        }
        let page_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_virtual_page_table"), contents: &table,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let size = wgpu::Extent3d { width: atlas.texture.width as u32,
            height: atlas.texture.height as u32, depth_or_array_layers: 1 };
        let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_virtual_atlas"), size, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &atlas_texture, mip_level: 0,
                origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &atlas.texture.rgba,
            wgpu::TexelCopyBufferLayout { offset: 0,
                bytes_per_row: Some(size.width * 4), rows_per_image: Some(size.height) },
            size,
        );
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("keystone_virtual_sampler"),
            mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let mut params = vec![0u8; 64];
        for (index, value) in [width as f32, height as f32,
            texture.width as f32, texture.height as f32].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [atlas.texture.width as f32, atlas.texture.height as f32,
            atlas.slots_x as f32, atlas.slots_y as f32].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [atlas.page_size as f32, grid_x as f32, grid_y as f32, 0.0]
            .iter().enumerate() {
            params[32 + index * 4..32 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_virtual_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_virtual_texture"),
            source: wgpu::ShaderSource::Wgsl(VIRTUAL_TEXTURE_SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_virtual_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: std::num::NonZeroU64::new(64) },
                    count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_virtual_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_virtual_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_virtual_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(
                    wgpu::BufferBinding { buffer: &params_buffer, offset: 0,
                        size: std::num::NonZeroU64::new(64) }) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: page_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_virtual_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_virtual_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Integrate particles in a compute shader and draw the live ones.
    #[cfg(feature = "gpu")]
    pub fn simulate_and_render_particles(
        &self, world: &crate::gpu_particles::ParticleComputeWorld,
        width: u32, height: u32,
    ) -> Result<(Vec<u8>, Vec<crate::gpu_particles::ParticleState>)> {
        use crate::gpu_particles::ParticleState;
        use crate::math3d::Vec3;
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("render dimensions must be positive")); }
        let capacity = world.capacity();
        let dt = 1.0f64 / 60.0;
        let mut bytes = Vec::with_capacity(capacity * 48);
        for slot in 0..capacity {
            let (position, velocity, age, lifetime, alive) = match world.particles().get(slot) {
                Some(particle) => (particle.position, particle.velocity, particle.age,
                    particle.lifetime, if particle.alive() { 1.0f32 } else { 0.0 }),
                None => (Vec3::ZERO, Vec3::ZERO, 0.0, 1.0, 0.0),
            };
            for value in [position.x as f32, position.y as f32, position.z as f32, 0.0] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [velocity.x as f32, velocity.y as f32, velocity.z as f32, 0.0] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [age as f32, lifetime as f32, alive, 0.0] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let particle_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_particles"), contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        });
        let mut compute_params = Vec::with_capacity(16);
        for value in [dt as f32] { compute_params.extend_from_slice(&value.to_le_bytes()); }
        for value in [world.report()["tick"].as_u64().unwrap_or(0) as u32,
            capacity as u32, world.emitters().len() as u32] {
            compute_params.extend_from_slice(&value.to_le_bytes());
        }
        let compute_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_particle_compute_params"), contents: &compute_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_particles_compute"),
            source: wgpu::ShaderSource::Wgsl(PARTICLES_COMPUTE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_particle_compute_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_particle_compute_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_particle_compute_pipeline"),
            layout: Some(&compute_pipeline_layout), module: &compute_shader,
            entry_point: Some("cs_main"), compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_particle_compute_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: particle_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: compute_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_particle_compute_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_particle_compute_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(capacity.div_ceil(64) as u32, 1, 1);
        }
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_particle_readback"), size: bytes.len() as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&particle_buffer, 0, &readback, 0, bytes.len() as u64);
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |result| { let _ = sender.send(result); });
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU particle poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU particle readback failed"))?;
                break;
            }
        }
        let read_f32 = |data: &[u8], index: usize| -> f32 {
            let start = index * 4;
            f32::from_le_bytes([data[start], data[start + 1], data[start + 2], data[start + 3]])
        };
        let mut live = Vec::new();
        {
            let view = readback.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU particle map failed"))?;
            for slot in 0..capacity {
                let base = slot * 12;
                if read_f32(&view, base + 10) < 0.5 { continue; }
                live.push(ParticleState {
                    position: Vec3::new(read_f32(&view, base) as f64,
                        read_f32(&view, base + 1) as f64, read_f32(&view, base + 2) as f64),
                    velocity: Vec3::new(read_f32(&view, base + 4) as f64,
                        read_f32(&view, base + 5) as f64, read_f32(&view, base + 6) as f64),
                    age: read_f32(&view, base + 8) as f64,
                    lifetime: read_f32(&view, base + 9) as f64,
                });
            }
        }
        readback.unmap();

        let target = self.shared_target(width, height);
        let render_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_particles_render"),
            source: wgpu::ShaderSource::Wgsl(PARTICLES_RENDER_SHADER.into()),
        });
        let mut viewport = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            viewport[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let render_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_particle_render_params"), contents: &viewport,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let render_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_particle_render_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let render_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_particle_render_pipeline_layout"),
            bind_group_layouts: &[Some(&render_layout)], ..Default::default()
        });
        let render_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_particle_render_pipeline"), layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState { module: &render_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &render_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let render_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_particle_render_bind"), layout: &render_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: particle_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: render_uniform.as_entire_binding() },
            ],
        });
        let mut render_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_particle_render_encoder"),
        });
        {
            let mut pass = render_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_particle_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&render_pipeline);
            pass.set_bind_group(0, &render_bind, &[]);
            pass.draw(0..6, 0..live.len() as u32);
        }
        self.queue.submit(std::iter::once(render_encoder.finish()));
        Ok((self.read_texture_rgba(&target.color, width, height)?, live))
    }

    /// Run GPU HiZ occlusion tests and draw only visible objects.
    #[cfg(feature = "gpu")]
    pub fn render_hiz_culled(
        &self, settings: &crate::hiz_culling::CullSettings,
        objects: &[crate::hiz_culling::HiZObject],
        hiz: &crate::hiz_culling::HiZBuffer,
        width: u32, height: u32,
    ) -> Result<(Vec<u8>, Vec<bool>)> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || objects.is_empty() {
            return Err(KeystoneError::invalid("HiZ render needs dimensions and objects"));
        }
        let size = objects.iter().map(|object| object.rect[2].max(object.rect[3]))
            .fold(1.0f64, f64::max);
        let level = (size.log2().floor().max(0.0) as usize).min(hiz.mip_count() - 1);
        let (level_width, level_height) = hiz.level_size(level);
        let mut object_bytes = Vec::with_capacity(objects.len() * 32);
        for object in objects {
            for value in [object.rect[0] as f32, object.rect[1] as f32,
                object.rect[2] as f32, object.rect[3] as f32] {
                object_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [object.depth as f32, object.id as f32, 0.0, 0.0] {
                object_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let object_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_hiz_objects"), contents: &object_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let zeros = vec![0u8; objects.len() * 4];
        let visibility_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_hiz_visibility"), contents: &zeros,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [level_width as f32, level_height as f32,
            objects.len() as f32, settings.bias as f32].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_hiz_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut hiz_bytes = Vec::with_capacity(level_width * level_height * 4);
        for value in &hiz.levels[level] { hiz_bytes.extend_from_slice(&value.to_le_bytes()); }
        let depth_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_hiz_depth"),
            size: wgpu::Extent3d { width: level_width as u32, height: level_height as u32,
                depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &depth_texture, mip_level: 0,
                origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &hiz_bytes,
            wgpu::TexelCopyBufferLayout { offset: 0,
                bytes_per_row: Some(level_width as u32 * 4),
                rows_per_image: Some(level_height as u32) },
            wgpu::Extent3d { width: level_width as u32, height: level_height as u32,
                depth_or_array_layers: 1 },
        );
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_hiz_cull"),
            source: wgpu::ShaderSource::Wgsl(HIZ_CULL_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_hiz_cull_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_hiz_cull_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_hiz_cull_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_hiz_cull_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: object_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: visibility_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&depth_view) },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_hiz_cull_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_hiz_cull_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(objects.len().div_ceil(64) as u32, 1, 1);
        }
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_hiz_visibility_readback"), size: zeros.len() as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&visibility_buffer, 0, &readback, 0, zeros.len() as u64);
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |result| { let _ = sender.send(result); });
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU HiZ poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU HiZ readback failed"))?;
                break;
            }
        }
        let mut visibility = Vec::with_capacity(objects.len());
        {
            let view = readback.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU HiZ map failed"))?;
            for index in 0..objects.len() {
                let start = index * 4;
                let word = u32::from_le_bytes([view[start], view[start + 1],
                    view[start + 2], view[start + 3]]);
                visibility.push(word != 0);
            }
        }
        readback.unmap();

        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_hiz_draw"),
            source: wgpu::ShaderSource::Wgsl(HIZ_DRAW_SHADER.into()),
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_hiz_draw_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_hiz_draw_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_hiz_draw_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_hiz_draw_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: object_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: visibility_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut draw_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_hiz_draw_encoder"),
        });
        {
            let mut pass = draw_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_hiz_draw_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..6, 0..objects.len() as u32);
        }
        self.queue.submit(std::iter::once(draw_encoder.finish()));
        Ok((self.read_texture_rgba(&target.color, width, height)?, visibility))
    }

    /// Build draw arguments in compute and render via wgpu draw_indirect.
    #[cfg(feature = "gpu")]
    pub fn render_indirect_culled(
        &self, settings: &crate::indirect_draw::IndirectSettings,
        objects: &[crate::hiz_culling::HiZObject], visibility: &[bool],
        width: u32, height: u32,
    ) -> Result<(Vec<u8>, crate::indirect_draw::DrawArgs, Vec<u32>)> {
        use crate::indirect_draw::DrawArgs;
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || objects.is_empty()
            || visibility.len() != objects.len()
            || visibility.len() > settings.max_instances as usize {
            return Err(KeystoneError::invalid("indirect draw inputs are inconsistent"));
        }
        let count = visibility.len();
        let vis_bytes: Vec<u32> = visibility.iter().map(|visible| if *visible { 1u32 } else { 0 }).collect();
        let visibility_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_indirect_visibility"),
            contents: bytemuck_cast(&vis_bytes),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let zeros = vec![0u32; settings.max_instances as usize];
        let draw_list_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_indirect_draw_list"),
            contents: bytemuck_cast(&zeros),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        });
        let initial_args = [settings.vertices_per_instance, 0u32, 0u32, 0u32];
        let indirect_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_indirect_args"),
            contents: bytemuck_cast(&initial_args),
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        });
        let mut object_bytes = Vec::with_capacity(count * 32);
        for object in objects {
            for value in [object.rect[0] as f32, object.rect[1] as f32,
                object.rect[2] as f32, object.rect[3] as f32] {
                object_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [object.depth as f32, object.id as f32, 0.0, 0.0] {
                object_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let object_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_indirect_objects"), contents: &object_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 16];
        for (index, value) in [count as u32, settings.vertices_per_instance].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_indirect_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_indirect_args"),
            source: wgpu::ShaderSource::Wgsl(INDIRECT_ARGS_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_indirect_args_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_indirect_args_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_indirect_args_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_indirect_args_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: visibility_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: indirect_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: draw_list_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_indirect_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_indirect_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        let args_readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_indirect_args_readback"), size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let list_readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_indirect_list_readback"),
            size: (settings.max_instances * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&indirect_buffer, 0, &args_readback, 0, 16);
        encoder.copy_buffer_to_buffer(&draw_list_buffer, 0, &list_readback, 0,
            (settings.max_instances * 4) as u64);
        self.queue.submit(std::iter::once(encoder.finish()));
        let (args_sender, args_receiver) = std::sync::mpsc::channel();
        args_readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = args_sender.send(result);
        });
        let (list_sender, list_receiver) = std::sync::mpsc::channel();
        list_readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = list_sender.send(result);
        });
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU indirect poll failed: {error}")))?;
            if let Ok(result) = args_receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU indirect args readback failed"))?;
                break;
            }
        }
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU indirect poll failed: {error}")))?;
            if let Ok(result) = list_receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU indirect list readback failed"))?;
                break;
            }
        }
        let read_word = |data: &[u8], index: usize| -> u32 {
            let start = index * 4;
            u32::from_le_bytes([data[start], data[start + 1], data[start + 2], data[start + 3]])
        };
        let (args, draw_list) = {
            let view = args_readback.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU indirect args map failed"))?;
            let list = list_readback.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU indirect list map failed"))?;
            let args = DrawArgs {
                vertex_count: read_word(&view, 0), instance_count: read_word(&view, 1),
                first_vertex: read_word(&view, 2), first_instance: read_word(&view, 3),
            };
            let draw_list = (0..args.instance_count as usize)
                .map(|index| read_word(&list, index)).collect::<Vec<_>>();
            (args, draw_list)
        };
        args_readback.unmap();
        list_readback.unmap();

        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_indirect_draw"),
            source: wgpu::ShaderSource::Wgsl(INDIRECT_DRAW_SHADER.into()),
        });
        let mut viewport = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            viewport[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let viewport_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_indirect_viewport"), contents: &viewport,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_indirect_draw_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_indirect_draw_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_indirect_draw_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_indirect_draw_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: draw_list_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: object_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: viewport_buffer.as_entire_binding() },
            ],
        });
        let mut draw_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_indirect_draw_encoder"),
        });
        {
            let mut pass = draw_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_indirect_draw_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw_indirect(&indirect_buffer, 0);
        }
        self.queue.submit(std::iter::once(draw_encoder.finish()));
        Ok((self.read_texture_rgba(&target.color, width, height)?, args, draw_list))
    }

    /// Select terrain tile LODs in compute and draw the clipmap.
    #[cfg(feature = "gpu")]
    pub fn render_clipmap(
        &self, settings: &crate::terrain_clipmap::ClipmapSettings,
        frame: &crate::terrain_clipmap::ClipmapFrame,
        width: u32, height: u32,
    ) -> Result<(Vec<u8>, Vec<u32>)> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || frame.tiles.is_empty() {
            return Err(KeystoneError::invalid("clipmap render needs tiles and dimensions"));
        }
        let mut tile_bytes = Vec::with_capacity(frame.tiles.len() * 32);
        for tile in &frame.tiles {
            for value in [tile.center.x as f32, tile.center.y as f32,
                tile.center.z as f32, 0.0] {
                tile_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [tile.key.level as f32, tile.key.x as f32,
                tile.key.y as f32, 0.0] {
                tile_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let tile_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_clipmap_tiles"), contents: &tile_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let zeros = vec![0u32; frame.tiles.len()];
        let lod_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_clipmap_lods"), contents: bytemuck_cast(&zeros),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [frame.camera.x as f32, frame.camera.y as f32,
            frame.camera.z as f32, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.tile_size as f32, settings.tiles as f32,
            settings.levels as f32, settings.seed as f32 * 0.01].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_clipmap_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_clipmap_lod"),
            source: wgpu::ShaderSource::Wgsl(CLIPMAP_LOD_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_clipmap_lod_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_clipmap_lod_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_clipmap_lod_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_clipmap_lod_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: tile_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lod_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_clipmap_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_clipmap_lod_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(frame.tiles.len().div_ceil(64) as u32, 1, 1);
        }
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_clipmap_lod_readback"), size: zeros.len() as u64 * 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&lod_buffer, 0, &readback, 0, zeros.len() as u64 * 4);
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |result| { let _ = sender.send(result); });
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU clipmap poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU clipmap readback failed"))?;
                break;
            }
        }
        let mut lods = Vec::with_capacity(frame.tiles.len());
        {
            let view = readback.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU clipmap map failed"))?;
            for index in 0..frame.tiles.len() {
                let start = index * 4;
                lods.push(u32::from_le_bytes([view[start], view[start + 1],
                    view[start + 2], view[start + 3]]));
            }
        }
        readback.unmap();

        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_clipmap_render"),
            source: wgpu::ShaderSource::Wgsl(CLIPMAP_RENDER_SHADER.into()),
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_clipmap_render_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_clipmap_render_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_clipmap_render_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_clipmap_render_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: tile_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lod_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut draw_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_clipmap_draw_encoder"),
        });
        {
            let mut pass = draw_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_clipmap_draw_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..6, 0..frame.tiles.len() as u32);
        }
        self.queue.submit(std::iter::once(draw_encoder.finish()));
        Ok((self.read_texture_rgba(&target.color, width, height)?, lods))
    }
    /// Cull shadow lights in compute, render a virtual atlas and apply it.
    #[cfg(feature = "gpu")]
    pub fn render_virtual_shadows(
        &self, settings: &crate::virtual_shadow::VirtualShadowSettings,
        lights: &[crate::virtual_shadow::ShadowLight], casters: &[crate::physics::AABB],
        width: u32, height: u32,
    ) -> Result<(Vec<u8>, Vec<u32>)> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || lights.is_empty()
            || lights.len() > settings.max_lights {
            return Err(KeystoneError::invalid("virtual shadow inputs are invalid"));
        }
        let mut light_bytes = Vec::with_capacity(lights.len() * 32);
        for light in lights {
            for value in [light.center.x as f32, light.center.y as f32,
                light.center.z as f32, light.radius as f32] {
                light_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [light.radius as f32, light.intensity as f32, 0.0, 0.0] {
                light_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let mut caster_bytes = Vec::with_capacity(casters.len().max(1) * 32);
        for box_ in casters {
            let low = box_.low();
            let high = box_.high();
            for value in [low.x as f32, low.y as f32, low.z as f32, 0.0] {
                caster_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [high.x as f32, high.y as f32, high.z as f32, 0.0] {
                caster_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        if casters.is_empty() { caster_bytes.resize(32, 0); }
        let light_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_vsm_lights"), contents: &light_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let caster_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_vsm_casters"), contents: &caster_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let zero_counts = vec![0u32; lights.len()];
        let counts_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_vsm_counts"), contents: bytemuck_cast(&zero_counts),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        });
        let mut cull_params = vec![0u8; 16];
        for (index, value) in [lights.len() as u32, casters.len() as u32].iter().enumerate() {
            cull_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let cull_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_vsm_cull_params"), contents: &cull_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let cull_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_vsm_cull"),
            source: wgpu::ShaderSource::Wgsl(VSM_CULL_SHADER.into()),
        });
        let cull_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_vsm_cull_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let cull_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_vsm_cull_pipeline_layout"),
            bind_group_layouts: &[Some(&cull_layout)], ..Default::default()
        });
        let cull_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_vsm_cull_pipeline"), layout: Some(&cull_pipeline_layout),
            module: &cull_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let cull_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_vsm_cull_bind"), layout: &cull_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: light_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: caster_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: counts_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: cull_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_vsm_cull_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_vsm_cull_pass"), ..Default::default()
            });
            pass.set_pipeline(&cull_pipeline);
            pass.set_bind_group(0, &cull_bind, &[]);
            pass.dispatch_workgroups(lights.len().div_ceil(64) as u32, 1, 1);
        }
        let counts_read = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_vsm_counts_read"), size: zero_counts.len() as u64 * 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&counts_buffer, 0, &counts_read, 0,
            zero_counts.len() as u64 * 4);
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        counts_read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU VSM poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU VSM readback failed"))?;
                break;
            }
        }
        let mut counts = Vec::with_capacity(lights.len());
        {
            let view = counts_read.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU VSM map failed"))?;
            for index in 0..lights.len() {
                let start = index * 4;
                counts.push(u32::from_le_bytes([view[start], view[start + 1],
                    view[start + 2], view[start + 3]]));
            }
        }
        counts_read.unmap();

        let atlas_size = settings.atlas_size;
        let atlas = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_vsm_atlas"),
            size: wgpu::Extent3d { width: atlas_size, height: atlas_size,
                depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_vsm_depth"),
            source: wgpu::ShaderSource::Wgsl(VSM_DEPTH_SHADER.into()),
        });
        let mut extent = vec![0u8; 16];
        for (index, value) in [10.0f32, 10.0, 0.0, 0.0].iter().enumerate() {
            extent[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let extent_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_vsm_extent"), contents: &extent,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let depth_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_vsm_depth_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let depth_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_vsm_depth_pipeline_layout"),
            bind_group_layouts: &[Some(&depth_layout)], ..Default::default()
        });
        let depth_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_vsm_depth_pipeline"), layout: Some(&depth_pipeline_layout),
            vertex: wgpu::VertexState { module: &depth_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &depth_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R32Float, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let depth_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_vsm_depth_bind"), layout: &depth_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: caster_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: extent_buffer.as_entire_binding() },
            ],
        });
        let mut depth_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_vsm_depth_encoder"),
        });
        {
            let mut pass = depth_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_vsm_depth_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &atlas_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }),
                        store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&depth_pipeline);
            pass.set_bind_group(0, &depth_bind, &[]);
            pass.draw(0..6, 0..casters.len().max(1) as u32);
        }
        self.queue.submit(std::iter::once(depth_encoder.finish()));

        let target = self.shared_target(width, height);
        let apply_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_vsm_apply"),
            source: wgpu::ShaderSource::Wgsl(VSM_APPLY_SHADER.into()),
        });
        let mut viewport = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            viewport[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let viewport_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_vsm_viewport"), contents: &viewport,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let apply_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_vsm_apply_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let apply_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_vsm_apply_pipeline_layout"),
            bind_group_layouts: &[Some(&apply_layout)], ..Default::default()
        });
        let apply_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_vsm_apply_pipeline"), layout: Some(&apply_pipeline_layout),
            vertex: wgpu::VertexState { module: &apply_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &apply_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let apply_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_vsm_apply_bind"), layout: &apply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 1, resource: viewport_buffer.as_entire_binding() },
            ],
        });
        let mut apply_encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_vsm_apply_encoder"),
        });
        {
            let mut pass = apply_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_vsm_apply_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&apply_pipeline);
            pass.set_bind_group(0, &apply_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(apply_encoder.finish()));
        Ok((self.read_texture_rgba(&target.color, width, height)?, counts))
    }

    /// Render terrain materials by blending layers through a splat mask.
    #[cfg(feature = "gpu")]
    pub fn render_terrain_splat(
        &self, runtime: &crate::terrain_splat::SplatRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || runtime.mask().is_empty() {
            return Err(KeystoneError::invalid("splat render needs dimensions and a mask"));
        }
        let resolution = runtime.document().resolution as u32;
        let mut mask_bytes = Vec::with_capacity(runtime.mask().len() * 4);
        for texel in runtime.mask() {
            for weight in texel.iter() {
                mask_bytes.push((weight.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
        let mask_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_splat_mask"),
            size: wgpu::Extent3d { width: resolution, height: resolution,
                depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &mask_texture, mip_level: 0,
                origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &mask_bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(resolution * 4),
                rows_per_image: Some(resolution) },
            wgpu::Extent3d { width: resolution, height: resolution, depth_or_array_layers: 1 },
        );
        let mask_view = mask_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("keystone_splat_sampler"),
            mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let mut layer_bytes = Vec::with_capacity(4 * 32);
        for layer in runtime.document().layers.iter() {
            for value in [layer.color.x as f32, layer.color.y as f32,
                layer.color.z as f32, layer.roughness as f32] {
                layer_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [layer.metallic as f32, 0.0, 0.0, 0.0] {
                layer_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        while layer_bytes.len() < 4 * 32 { layer_bytes.extend_from_slice(&[0u8; 32]); }
        let layer_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_splat_layers"), contents: &layer_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [0.4f32, 0.8, 0.3, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_splat_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_terrain_splat"),
            source: wgpu::ShaderSource::Wgsl(TERRAIN_SPLAT_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_splat_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_splat_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_splat_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_splat_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&mask_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: layer_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_splat_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_splat_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Render an ocean surface shaded from its fixed-step FFT height field.
    #[cfg(feature = "gpu")]
    pub fn render_ocean(
        &self, runtime: &crate::ocean_surface::OceanRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || runtime.heights().is_empty() {
            return Err(KeystoneError::invalid("ocean render needs dimensions and heights"));
        }
        let grid = runtime.settings().grid as u32;
        let mut bytes = Vec::with_capacity(runtime.heights().len() * 4);
        for height_value in runtime.heights() { bytes.extend_from_slice(&(*height_value as f32).to_le_bytes()); }
        let height_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_ocean_heights"),
            size: wgpu::Extent3d { width: grid, height: grid, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &height_texture, mip_level: 0,
                origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(grid * 4),
                rows_per_image: Some(grid) },
            wgpu::Extent3d { width: grid, height: grid, depth_or_array_layers: 1 },
        );
        let height_view = height_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("keystone_ocean_sampler"),
            mag_filter: wgpu::FilterMode::Nearest, min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [0.4f32, 0.8, 0.3, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_ocean_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_ocean_surface"),
            source: wgpu::ShaderSource::Wgsl(OCEAN_SURFACE_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_ocean_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_ocean_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_ocean_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_ocean_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&height_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_ocean_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_ocean_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Project active decals through a fullscreen WGSL pass.
    #[cfg(feature = "gpu")]
    pub fn render_decals(
        &self, runtime: &crate::decal_system::DecalRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("decal render needs positive dimensions"));
        }
        let projected = runtime.projected();
        let mut bytes = Vec::with_capacity(projected.len().max(1) * 32);
        for (rect, color) in &projected {
            for value in rect { bytes.extend_from_slice(&(*value as f32).to_le_bytes()); }
            for value in color { bytes.extend_from_slice(&(*value as f32).to_le_bytes()); }
        }
        if projected.is_empty() { bytes.resize(32, 0); }
        let decal_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_decals"), contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        params[16..20].copy_from_slice(&(projected.len() as u32).to_le_bytes());
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_decal_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_decal_project"),
            source: wgpu::ShaderSource::Wgsl(DECAL_PROJECT_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_decal_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_decal_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_decal_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_decal_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: decal_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_decal_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_decal_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Integrate volumetric density in compute and composite the fog.
    #[cfg(feature = "gpu")]
    pub fn render_volumetric_fog(
        &self, runtime: &crate::volumetric_fog::FogRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("fog render needs positive dimensions"));
        }
        let count = (width * height) as usize;
        let zeros = vec![0.0f32; count];
        let integral_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_fog_integral"), contents: bytemuck_cast(&zeros),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let settings = runtime.settings();
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, runtime.report()["time"].as_f64().unwrap_or(0.0) as f32,
            settings.density as f32].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.anisotropy as f32, settings.height_falloff as f32,
            settings.steps as f32, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_fog_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_fog_integrate"),
            source: wgpu::ShaderSource::Wgsl(FOG_INTEGRATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_fog_integrate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_fog_integrate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_fog_integrate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_fog_integrate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: integral_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_fog_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_fog_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }

        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_fog_composite"),
            source: wgpu::ShaderSource::Wgsl(FOG_COMPOSITE_SHADER.into()),
        });
        let mut ambient = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            ambient[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.ambient.x as f32, settings.ambient.y as f32,
            settings.ambient.z as f32, 0.0].iter().enumerate() {
            ambient[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let ambient_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_fog_ambient"), contents: &ambient,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_fog_composite_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_fog_composite_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_fog_composite_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_fog_composite_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: integral_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: ambient_buffer.as_entire_binding() },
            ],
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_fog_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Trace screen-space reflections in compute and composite them.
    #[cfg(feature = "gpu")]
    pub fn render_ssr(
        &self, runtime: &crate::screen_space_reflections::SSRRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("SSR render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let hits_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_ssr_hits"), contents: bytemuck_cast(&vec![0.0f32; count]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32,
            runtime.report()["time"].as_f64().unwrap_or(0.0) as f32,
            settings.intensity as f32].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.thickness as f32, settings.roughness_cutoff as f32,
            settings.max_distance as f32, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_ssr_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_ssr_trace"),
            source: wgpu::ShaderSource::Wgsl(SSR_TRACE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_ssr_trace_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_ssr_trace_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_ssr_trace_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_ssr_trace_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: hits_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_ssr_composite"),
            source: wgpu::ShaderSource::Wgsl(SSR_COMPOSITE_SHADER.into()),
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_ssr_composite_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_ssr_composite_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_ssr_composite_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_ssr_composite_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: hits_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_ssr_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_ssr_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_ssr_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Compute screen-space contact shadows and composite them.
    #[cfg(feature = "gpu")]
    pub fn render_contact_shadows(
        &self, runtime: &crate::screen_space_contact_shadows::ContactShadowRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("Contact shadow render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let occlusion_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_contact_occlusion"), contents: bytemuck_cast(&vec![0.0f32; count]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32,
            runtime.report()["time"].as_f64().unwrap_or(0.0) as f32,
            settings.intensity as f32].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.samples as f32, settings.radius as f32,
            settings.intensity as f32, settings.bias as f32].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_contact_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_contact_trace"),
            source: wgpu::ShaderSource::Wgsl(CONTACT_SHADOWS_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_contact_trace_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_contact_trace_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_contact_trace_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_contact_trace_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: occlusion_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_contact_composite"),
            source: wgpu::ShaderSource::Wgsl(CONTACT_COMPOSITE_SHADER.into()),
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_contact_composite_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_contact_composite_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_contact_composite_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_contact_composite_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: occlusion_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_contact_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_contact_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_contact_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Select mesh cluster LODs in compute and draw the resulting tiles.
    #[cfg(feature = "gpu")]
    pub fn render_mesh_clusters(
        &self, runtime: &crate::mesh_cluster_lod::MeshClusterRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || runtime.clusters().is_empty() {
            return Err(KeystoneError::invalid("cluster render needs dimensions and clusters"));
        }
        let count = runtime.clusters().len();
        let mut cluster_bytes = Vec::with_capacity(count * 32);
        for cluster in runtime.clusters() {
            for value in [cluster.center.x as f32, cluster.center.y as f32,
                cluster.center.z as f32, cluster.radius as f32] {
                cluster_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [cluster.id as f32, cluster.triangles as f32,
                cluster.error as f32, 0.0] {
                cluster_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let cluster_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_clusters"), contents: &cluster_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let zeros = vec![0u32; count];
        let level_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cluster_levels"), contents: bytemuck_cast(&zeros),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        let camera = runtime.camera();
        for (index, value) in [camera.x as f32, camera.y as f32, camera.z as f32, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [count as f32, 0.0, 0.0, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cluster_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cluster_lod_compute"),
            source: wgpu::ShaderSource::Wgsl(CLUSTER_LOD_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cluster_lod_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cluster_lod_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_cluster_lod_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cluster_lod_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cluster_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: level_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cluster_draw"),
            source: wgpu::ShaderSource::Wgsl(CLUSTER_DRAW_SHADER.into()),
        });
        let mut viewport = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            viewport[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let viewport_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cluster_viewport"), contents: &viewport,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cluster_draw_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cluster_draw_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_cluster_draw_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cluster_draw_bind"), layout: &draw_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cluster_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: level_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: viewport_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_cluster_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_cluster_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_cluster_draw_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..6, 0..count as u32);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Accelerate particles in compute and draw the field-driven result.
    #[cfg(feature = "gpu")]
    pub fn render_particle_forces(
        &self, runtime: &crate::particle_force_fields::ForceFieldRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || runtime.fields().is_empty() {
            return Err(KeystoneError::invalid("force render needs dimensions and fields"));
        }
        let mut field_bytes = Vec::with_capacity(runtime.fields().len() * 32);
        for field in runtime.fields() {
            for value in [field.center.x as f32, field.center.y as f32,
                field.center.z as f32, field.radius as f32] {
                field_bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [field.radius as f32, field.strength as f32,
                field.kind.code() as f32, 0.0] {
                field_bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let field_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_force_fields"), contents: &field_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let particle_count = 16usize;
        let mut particle_data = Vec::with_capacity(particle_count * 4);
        for index in 0..particle_count {
            let angle = index as f32 * 0.3927;
            particle_data.extend_from_slice(&[angle.cos() * 0.5, angle.sin() * 0.5, 0.0, 0.5]);
        }
        let particle_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_force_particles"), contents: bytemuck_cast(&particle_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 16];
        for (index, value) in [runtime.fields().len() as f32, particle_count as f32,
            1.0f32 / 60.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_force_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_particle_forces"),
            source: wgpu::ShaderSource::Wgsl(PARTICLE_FORCES_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_particle_forces_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_particle_forces_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_particle_forces_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_particle_forces_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: field_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: particle_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let draw_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_particle_force_draw"),
            source: wgpu::ShaderSource::Wgsl(PARTICLE_FORCE_DRAW_SHADER.into()),
        });
        let draw_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_particle_force_draw_layout"),
            entries: &[wgpu::BindGroupLayoutEntry { binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false, min_binding_size: None }, count: None }],
        });
        let draw_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_particle_force_draw_pipeline_layout"),
            bind_group_layouts: &[Some(&draw_layout)], ..Default::default()
        });
        let draw_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_particle_force_draw_pipeline"), layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState { module: &draw_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &draw_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let draw_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_particle_force_draw_bind"), layout: &draw_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: particle_buffer.as_entire_binding() }],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_particle_forces_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_particle_forces_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(particle_count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_particle_force_draw_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&draw_pipeline);
            pass.set_bind_group(0, &draw_bind, &[]);
            pass.draw(0..6, 0..particle_count as u32);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Resolve temporal history in compute and present the accumulated frame.
    #[cfg(feature = "gpu")]
    pub fn render_temporal_aa(
        &self, runtime: &crate::temporal_aa::TaaRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 || runtime.history().is_empty() {
            return Err(KeystoneError::invalid("TAA render needs dimensions and history"));
        }
        let settings = runtime.settings();
        let history = runtime.history();
        let current_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_taa_current"), contents: bytemuck_cast(history),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let history_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_taa_history"), contents: bytemuck_cast(history),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut resolve_params = vec![0u8; 16];
        for (index, value) in [history.len() as f32, settings.blend as f32,
            if settings.clamp_history { 1.0 } else { 0.0 }, 0.0].iter().enumerate() {
            resolve_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let resolve_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_taa_resolve_params"), contents: &resolve_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let resolve_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_taa_resolve"),
            source: wgpu::ShaderSource::Wgsl(TAA_RESOLVE_SHADER.into()),
        });
        let resolve_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_taa_resolve_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let resolve_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_taa_resolve_pipeline_layout"),
            bind_group_layouts: &[Some(&resolve_layout)], ..Default::default()
        });
        let resolve_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_taa_resolve_pipeline"), layout: Some(&resolve_pipeline_layout),
            module: &resolve_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let resolve_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_taa_resolve_bind"), layout: &resolve_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: current_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: history_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: resolve_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_taa_present"),
            source: wgpu::ShaderSource::Wgsl(TAA_PRESENT_SHADER.into()),
        });
        let mut viewport = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            viewport[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let viewport_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_taa_viewport"), contents: &viewport,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_taa_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_taa_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_taa_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_taa_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: history_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: viewport_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_taa_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_taa_pass"), ..Default::default()
            });
            pass.set_pipeline(&resolve_pipeline);
            pass.set_bind_group(0, &resolve_bind, &[]);
            pass.dispatch_workgroups(history.len().div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_taa_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate motion vectors in compute and visualize them.
    #[cfg(feature = "gpu")]
    pub fn render_motion_vectors(
        &self, runtime: &crate::motion_vectors::MotionFieldRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("motion render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let vector_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_motion_vectors"), contents: bytemuck_cast(&vec![0.0f32; count * 2]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 48];
        let camera = runtime.camera();
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [camera.x as f32, camera.y as f32, camera.z as f32, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.depth_scale as f32, settings.velocity_scale as f32, 0.0, 0.0].iter().enumerate() {
            params[32 + index * 4..32 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let params_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_motion_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_motion_generate"),
            source: wgpu::ShaderSource::Wgsl(MOTION_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_motion_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_motion_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_motion_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_motion_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: vector_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_motion_present"),
            source: wgpu::ShaderSource::Wgsl(MOTION_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_motion_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_motion_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_motion_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_motion_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: vector_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params_buffer.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_motion_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_motion_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_motion_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Compute circle-of-confusion in compute and present a defocused image.
    #[cfg(feature = "gpu")]
    pub fn render_depth_of_field(
        &self, runtime: &crate::depth_of_field::DofRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("DoF render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let depth_data: Vec<f32> = runtime.depth().iter().copied().collect();
        let depth_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_dof_depth"), contents: bytemuck_cast(&depth_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let coc_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_dof_coc"), contents: bytemuck_cast(&vec![0.0f32; count]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut dof_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            dof_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.focus_distance as f32, settings.aperture as f32,
            settings.focal_length as f32, 0.0].iter().enumerate() {
            dof_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let dof_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_dof_params"), contents: &dof_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_dof_coc"),
            source: wgpu::ShaderSource::Wgsl(DOF_COC_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_dof_coc_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_dof_coc_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_dof_coc_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_dof_coc_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: depth_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: coc_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: dof_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_dof_bokeh"),
            source: wgpu::ShaderSource::Wgsl(DOF_BOKEH_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_dof_bokeh_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_dof_bokeh_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_dof_bokeh_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_dof_bokeh_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: coc_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: dof_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_dof_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_dof_coc_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_dof_bokeh_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate ambient occlusion in compute and composite the lit result.
    #[cfg(feature = "gpu")]
    pub fn render_ambient_occlusion(
        &self, runtime: &crate::ambient_occlusion::AoRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("AO render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let depth_data: Vec<f32> = runtime.depth().iter().copied().collect();
        let depth_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_ao_depth"), contents: bytemuck_cast(&depth_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let ao_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_ao_field"), contents: bytemuck_cast(&vec![0.0f32; count]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut ao_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            ao_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.radius as f32, settings.intensity as f32,
            settings.bias as f32, 0.0].iter().enumerate() {
            ao_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let ao_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_ao_params"), contents: &ao_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_ao_generate"),
            source: wgpu::ShaderSource::Wgsl(AO_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_ao_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_ao_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_ao_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_ao_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: depth_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: ao_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: ao_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let composite_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_ao_composite"),
            source: wgpu::ShaderSource::Wgsl(AO_COMPOSITE_SHADER.into()),
        });
        let composite_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_ao_composite_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let composite_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_ao_composite_pipeline_layout"),
            bind_group_layouts: &[Some(&composite_layout)], ..Default::default()
        });
        let composite_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_ao_composite_pipeline"), layout: Some(&composite_pipeline_layout),
            vertex: wgpu::VertexState { module: &composite_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &composite_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let composite_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_ao_composite_bind"), layout: &composite_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ao_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: ao_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_ao_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_ao_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_ao_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&composite_pipeline);
            pass.set_bind_group(0, &composite_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Accumulate motion blur in compute and present the result.
    #[cfg(feature = "gpu")]
    pub fn render_motion_blur(
        &self, runtime: &crate::motion_blur::BlurRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("blur render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let mut velocity_data = Vec::with_capacity(count * 2);
        for (x, y) in runtime.velocity() { velocity_data.push(*x); velocity_data.push(*y); }
        let velocity_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_blur_velocity"), contents: bytemuck_cast(&velocity_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let result_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_blur_result"), contents: bytemuck_cast(&vec![0.0f32; count]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut blur_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            blur_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.shutter as f32, 0.0, 0.0, 0.0].iter().enumerate() {
            blur_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let blur_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_blur_params"), contents: &blur_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_blur_accumulate"),
            source: wgpu::ShaderSource::Wgsl(BLUR_ACCUMULATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_blur_accumulate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_blur_accumulate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_blur_accumulate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_blur_accumulate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: velocity_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: result_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: blur_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_blur_present"),
            source: wgpu::ShaderSource::Wgsl(BLUR_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_blur_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_blur_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_blur_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_blur_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: result_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: blur_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_blur_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_blur_accumulate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_blur_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate analytic sky luminance in compute and present the atmosphere.
    #[cfg(feature = "gpu")]
    pub fn render_atmosphere(
        &self, runtime: &crate::atmosphere::AtmosphereRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("atmosphere render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let luminance_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_sky_luminance"), contents: bytemuck_cast(runtime.luminance()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut sky_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            sky_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.rayleigh as f32, settings.turbidity as f32,
            settings.sun as f32, 0.0].iter().enumerate() {
            sky_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let sky_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_sky_params"), contents: &sky_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_atmosphere_generate"),
            source: wgpu::ShaderSource::Wgsl(ATMOSPHERE_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_atmosphere_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_atmosphere_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_atmosphere_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_atmosphere_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: luminance_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: sky_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_atmosphere_present"),
            source: wgpu::ShaderSource::Wgsl(ATMOSPHERE_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_atmosphere_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_atmosphere_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_atmosphere_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_atmosphere_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: luminance_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: sky_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_atmosphere_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_atmosphere_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_atmosphere_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Build a tone-mapping LUT in compute and apply it to a procedural HDR frame.
    #[cfg(feature = "gpu")]
    pub fn render_tone_mapping(
        &self, runtime: &crate::tone_mapping::ToneRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("tone render needs positive dimensions")); }
        let settings = runtime.settings();
        let bins = settings.bins;
        let lut_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_tone_lut"), contents: bytemuck_cast(&vec![0.0f32; bins]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut tone_params = vec![0u8; 32];
        for (index, value) in [bins as f32, settings.key as f32, settings.gamma as f32,
            settings.curve.code() as f32].iter().enumerate() {
            tone_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [runtime.exposure() as f32, width as f32, height as f32, 0.0].iter().enumerate() {
            tone_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let tone_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_tone_params"), contents: &tone_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_tone_lut"),
            source: wgpu::ShaderSource::Wgsl(TONE_LUT_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_tone_lut_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_tone_lut_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_tone_lut_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_tone_lut_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: lut_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: tone_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let apply_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_tone_apply"),
            source: wgpu::ShaderSource::Wgsl(TONE_APPLY_SHADER.into()),
        });
        let apply_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_tone_apply_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let apply_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_tone_apply_pipeline_layout"),
            bind_group_layouts: &[Some(&apply_layout)], ..Default::default()
        });
        let apply_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_tone_apply_pipeline"), layout: Some(&apply_pipeline_layout),
            vertex: wgpu::VertexState { module: &apply_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &apply_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let apply_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_tone_apply_bind"), layout: &apply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: lut_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: tone_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_tone_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_tone_lut_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(bins.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_tone_apply_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&apply_pipeline);
            pass.set_bind_group(0, &apply_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate chromatic offsets in compute and apply them to a source frame.
    #[cfg(feature = "gpu")]
    pub fn render_chromatic_aberration(
        &self, runtime: &crate::chromatic_aberration::ChromaticRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("chromatic render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let mut offset_data = Vec::with_capacity(count * 2);
        for (x, y) in runtime.offsets() { offset_data.push(*x); offset_data.push(*y); }
        let offset_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_chromatic_offsets"), contents: bytemuck_cast(&offset_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut chromatic_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            chromatic_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [runtime.strength() as f32,
            if settings.radial { 1.0 } else { 0.0 }, 0.0, 0.0].iter().enumerate() {
            chromatic_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let chromatic_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_chromatic_params"), contents: &chromatic_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_chromatic_generate"),
            source: wgpu::ShaderSource::Wgsl(CHROMATIC_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_chromatic_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_chromatic_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_chromatic_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_chromatic_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: offset_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: chromatic_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let apply_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_chromatic_apply"),
            source: wgpu::ShaderSource::Wgsl(CHROMATIC_APPLY_SHADER.into()),
        });
        let apply_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_chromatic_apply_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let apply_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_chromatic_apply_pipeline_layout"),
            bind_group_layouts: &[Some(&apply_layout)], ..Default::default()
        });
        let apply_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_chromatic_apply_pipeline"), layout: Some(&apply_pipeline_layout),
            vertex: wgpu::VertexState { module: &apply_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &apply_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let apply_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_chromatic_apply_bind"), layout: &apply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: offset_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: chromatic_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_chromatic_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_chromatic_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_chromatic_apply_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&apply_pipeline);
            pass.set_bind_group(0, &apply_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate deterministic grain in compute and apply it to a source frame.
    #[cfg(feature = "gpu")]
    pub fn render_film_grain(
        &self, runtime: &crate::film_grain::GrainRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("grain render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let noise_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_grain_noise"), contents: bytemuck_cast(runtime.noise()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut grain_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            grain_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.intensity as f32,
            if settings.monochrome { 1.0 } else { 0.0 }, runtime.seed() as f32, 0.0].iter().enumerate() {
            grain_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let grain_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_grain_params"), contents: &grain_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_grain_generate"),
            source: wgpu::ShaderSource::Wgsl(GRAIN_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_grain_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_grain_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_grain_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_grain_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: noise_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: grain_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let apply_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_grain_apply"),
            source: wgpu::ShaderSource::Wgsl(GRAIN_APPLY_SHADER.into()),
        });
        let apply_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_grain_apply_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let apply_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_grain_apply_pipeline_layout"),
            bind_group_layouts: &[Some(&apply_layout)], ..Default::default()
        });
        let apply_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_grain_apply_pipeline"), layout: Some(&apply_pipeline_layout),
            vertex: wgpu::VertexState { module: &apply_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &apply_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let apply_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_grain_apply_bind"), layout: &apply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: noise_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: grain_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_grain_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_grain_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_grain_apply_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&apply_pipeline);
            pass.set_bind_group(0, &apply_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate a wind field in compute and visualize its vectors.
    #[cfg(feature = "gpu")]
    pub fn render_wind_field(
        &self, runtime: &crate::wind_field::WindRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("wind render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let mut vector_data = Vec::with_capacity(count * 2);
        for (x, y) in runtime.vectors() { vector_data.push(*x); vector_data.push(*y); }
        let vector_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_wind_vectors"), contents: bytemuck_cast(&vector_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut wind_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            wind_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [runtime.time() as f32, settings.strength as f32,
            settings.frequency as f32, 0.0].iter().enumerate() {
            wind_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let wind_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_wind_params"), contents: &wind_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_wind_generate"),
            source: wgpu::ShaderSource::Wgsl(WIND_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_wind_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_wind_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_wind_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_wind_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: vector_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wind_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_wind_present"),
            source: wgpu::ShaderSource::Wgsl(WIND_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_wind_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_wind_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_wind_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_wind_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: vector_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wind_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_wind_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_wind_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_wind_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Draw deterministic scatter placements as instanced quads.
    #[cfg(feature = "gpu")]
    pub fn render_scatter_field(
        &self, runtime: &crate::scatter_field::ScatterRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("scatter render needs positive dimensions")); }
        let settings = runtime.settings();
        let mut point_data = Vec::with_capacity(runtime.points().len() * 2);
        for point in runtime.points() { point_data.push(point.x as f32); point_data.push(point.y as f32); }
        if point_data.is_empty() { return Err(KeystoneError::invalid("scatter render needs points")); }
        let point_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_scatter_points"), contents: bytemuck_cast(&point_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut scatter_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            scatter_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.width as f32, settings.height as f32, 0.0, 0.0].iter().enumerate() {
            scatter_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let scatter_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_scatter_params"), contents: &scatter_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_scatter_draw"),
            source: wgpu::ShaderSource::Wgsl(SCATTER_DRAW_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_scatter_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_scatter_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_scatter_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_scatter_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: point_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: scatter_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_scatter_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_scatter_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..6, 0..runtime.points().len() as u32);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate cloud density in compute and present the cloud-filled sky.
    #[cfg(feature = "gpu")]
    pub fn render_volumetric_clouds(
        &self, runtime: &crate::volumetric_cloud::CloudRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("cloud render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let density_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cloud_density"), contents: bytemuck_cast(runtime.density()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut cloud_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            cloud_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.coverage as f32, settings.density as f32,
            runtime.time() as f32, 0.0].iter().enumerate() {
            cloud_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let cloud_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cloud_params"), contents: &cloud_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cloud_generate"),
            source: wgpu::ShaderSource::Wgsl(CLOUD_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cloud_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cloud_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_cloud_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cloud_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: density_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: cloud_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cloud_present"),
            source: wgpu::ShaderSource::Wgsl(CLOUD_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cloud_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cloud_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_cloud_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cloud_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: density_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: cloud_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_cloud_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_cloud_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_cloud_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate a light cookie in compute and project it onto a lit surface.
    #[cfg(feature = "gpu")]
    pub fn render_light_cookie(
        &self, runtime: &crate::light_cookie::CookieRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("cookie render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let cookie_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cookie_attenuation"), contents: bytemuck_cast(runtime.attenuation()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut cookie_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            cookie_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.scale as f32, runtime.rotation() as f32, 0.0, 0.0].iter().enumerate() {
            cookie_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let cookie_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cookie_params"), contents: &cookie_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cookie_generate"),
            source: wgpu::ShaderSource::Wgsl(COOKIE_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cookie_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cookie_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_cookie_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cookie_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cookie_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: cookie_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let project_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cookie_project"),
            source: wgpu::ShaderSource::Wgsl(COOKIE_PROJECT_SHADER.into()),
        });
        let project_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cookie_project_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let project_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cookie_project_pipeline_layout"),
            bind_group_layouts: &[Some(&project_layout)], ..Default::default()
        });
        let project_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_cookie_project_pipeline"), layout: Some(&project_pipeline_layout),
            vertex: wgpu::VertexState { module: &project_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &project_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let project_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cookie_project_bind"), layout: &project_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cookie_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: cookie_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_cookie_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_cookie_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_cookie_project_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&project_pipeline);
            pass.set_bind_group(0, &project_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate irradiance samples in compute and visualize a volume slice.
    #[cfg(feature = "gpu")]
    pub fn render_irradiance_volume(
        &self, runtime: &crate::irradiance_volume::IrradianceRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("irradiance render needs positive dimensions")); }
        let settings = runtime.settings();
        let cells = settings.cols * settings.rows;
        let sample_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_irradiance_samples"), contents: bytemuck_cast(runtime.samples()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut volume_params = vec![0u8; 32];
        for (index, value) in [settings.cols as f32, settings.rows as f32, 0.0, 0.0].iter().enumerate() {
            volume_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.spacing as f32, settings.intensity as f32, 0.0, 0.0].iter().enumerate() {
            volume_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let volume_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_irradiance_volume_params"), contents: &volume_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut view_params = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, settings.cols as f32,
            settings.rows as f32].iter().enumerate() {
            view_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let view_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_irradiance_view_params"), contents: &view_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_irradiance_generate"),
            source: wgpu::ShaderSource::Wgsl(IRRADIANCE_GENERATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_irradiance_generate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_irradiance_generate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_irradiance_generate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_irradiance_generate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: sample_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: volume_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_irradiance_present"),
            source: wgpu::ShaderSource::Wgsl(IRRADIANCE_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_irradiance_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_irradiance_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_irradiance_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_irradiance_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: sample_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: view_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_irradiance_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_irradiance_generate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(cells.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_irradiance_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Build a grading LUT in compute and apply it to a procedural frame.
    #[cfg(feature = "gpu")]
    pub fn render_color_grading(
        &self, runtime: &crate::color_grading::GradingRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("grading render needs positive dimensions")); }
        let settings = runtime.settings();
        let bins = settings.bins;
        let lut_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_grading_lut"), contents: bytemuck_cast(&vec![0.0f32; bins * 3]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut grading_params = vec![0u8; 32];
        for (index, value) in [bins as f32, width as f32, height as f32, 0.0].iter().enumerate() {
            grading_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [runtime.lift() as f32, settings.gamma as f32,
            settings.gain as f32, settings.saturation as f32].iter().enumerate() {
            grading_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let grading_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_grading_params"), contents: &grading_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_grading_lut"),
            source: wgpu::ShaderSource::Wgsl(GRADING_LUT_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_grading_lut_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_grading_lut_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_grading_lut_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_grading_lut_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: lut_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: grading_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let apply_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_grading_apply"),
            source: wgpu::ShaderSource::Wgsl(GRADING_APPLY_SHADER.into()),
        });
        let apply_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_grading_apply_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let apply_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_grading_apply_pipeline_layout"),
            bind_group_layouts: &[Some(&apply_layout)], ..Default::default()
        });
        let apply_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_grading_apply_pipeline"), layout: Some(&apply_pipeline_layout),
            vertex: wgpu::VertexState { module: &apply_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &apply_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let apply_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_grading_apply_bind"), layout: &apply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: lut_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: grading_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_grading_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_grading_lut_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups((bins * 3).div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_grading_apply_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&apply_pipeline);
            pass.set_bind_group(0, &apply_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Detect subpixel edges in compute and blend an anti-aliased frame.
    #[cfg(feature = "gpu")]
    pub fn render_smaa(
        &self, runtime: &crate::smaa::SmaaRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("SMAA render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let edge_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_smaa_edges"), contents: bytemuck_cast(runtime.edges()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut smaa_params = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, settings.threshold as f32,
            settings.search as f32].iter().enumerate() {
            smaa_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let smaa_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_smaa_params"), contents: &smaa_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_smaa_edges"),
            source: wgpu::ShaderSource::Wgsl(SMAA_EDGES_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_smaa_edges_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_smaa_edges_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_smaa_edges_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_smaa_edges_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: edge_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: smaa_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let blend_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_smaa_blend"),
            source: wgpu::ShaderSource::Wgsl(SMAA_BLEND_SHADER.into()),
        });
        let blend_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_smaa_blend_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let blend_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_smaa_blend_pipeline_layout"),
            bind_group_layouts: &[Some(&blend_layout)], ..Default::default()
        });
        let blend_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_smaa_blend_pipeline"), layout: Some(&blend_pipeline_layout),
            vertex: wgpu::VertexState { module: &blend_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &blend_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let blend_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_smaa_blend_bind"), layout: &blend_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: edge_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: smaa_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_smaa_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_smaa_edges_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_smaa_blend_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&blend_pipeline);
            pass.set_bind_group(0, &blend_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Accumulate light shafts in compute and present the result.
    #[cfg(feature = "gpu")]
    pub fn render_light_shaft(
        &self, runtime: &crate::light_shaft::ShaftRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("shaft render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let shaft_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_shaft_field"), contents: bytemuck_cast(runtime.shafts()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut shaft_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            shaft_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let sun = runtime.sun();
        for (index, value) in [settings.density as f32, settings.decay as f32,
            sun.0 as f32, sun.1 as f32].iter().enumerate() {
            shaft_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let shaft_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_shaft_params"), contents: &shaft_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_shaft_accumulate"),
            source: wgpu::ShaderSource::Wgsl(SHAFT_ACCUMULATE_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_shaft_accumulate_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_shaft_accumulate_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_shaft_accumulate_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_shaft_accumulate_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: shaft_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: shaft_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_shaft_present"),
            source: wgpu::ShaderSource::Wgsl(SHAFT_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_shaft_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_shaft_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_shaft_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_shaft_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: shaft_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: shaft_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_shaft_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_shaft_accumulate_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_shaft_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate planar offsets in compute and project a reflection.
    #[cfg(feature = "gpu")]
    pub fn render_planar_reflection(
        &self, runtime: &crate::planar_reflection::PlanarRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("planar render needs positive dimensions")); }
        let settings = runtime.settings();
        let count = (width * height) as usize;
        let mut offset_data = Vec::with_capacity(count * 2);
        for (x, y) in runtime.offsets() { offset_data.push(*x); offset_data.push(*y); }
        let offset_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_planar_offsets"), contents: bytemuck_cast(&offset_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut planar_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            planar_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [runtime.plane() as f32, settings.roughness as f32, 0.0, 0.0].iter().enumerate() {
            planar_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let planar_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_planar_params"), contents: &planar_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_planar_offsets"),
            source: wgpu::ShaderSource::Wgsl(PLANAR_OFFSETS_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_planar_offsets_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_planar_offsets_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_planar_offsets_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_planar_offsets_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: offset_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: planar_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let project_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_planar_project"),
            source: wgpu::ShaderSource::Wgsl(PLANAR_PROJECT_SHADER.into()),
        });
        let project_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_planar_project_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let project_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_planar_project_pipeline_layout"),
            bind_group_layouts: &[Some(&project_layout)], ..Default::default()
        });
        let project_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_planar_project_pipeline"), layout: Some(&project_pipeline_layout),
            vertex: wgpu::VertexState { module: &project_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &project_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let project_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_planar_project_bind"), layout: &project_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: offset_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: planar_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_planar_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_planar_offsets_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_planar_project_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&project_pipeline);
            pass.set_bind_group(0, &project_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Generate scene luminance in compute and apply adapted exposure.
    #[cfg(feature = "gpu")]
    pub fn render_auto_exposure(
        &self, runtime: &crate::auto_exposure::AutoExposureRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("exposure render needs positive dimensions")); }
        let count = (width * height) as usize;
        let luminance_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_exposure_luminance"), contents: bytemuck_cast(&vec![0.0f32; count]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut exposure_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            exposure_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [runtime.time() as f32, runtime.ev() as f32, 0.0, 0.0].iter().enumerate() {
            exposure_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let exposure_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_exposure_params"), contents: &exposure_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_exposure_field"),
            source: wgpu::ShaderSource::Wgsl(EXPOSURE_FIELD_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_exposure_field_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_exposure_field_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_exposure_field_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_exposure_field_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: luminance_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: exposure_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let apply_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_exposure_apply"),
            source: wgpu::ShaderSource::Wgsl(EXPOSURE_APPLY_SHADER.into()),
        });
        let apply_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_exposure_apply_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let apply_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_exposure_apply_pipeline_layout"),
            bind_group_layouts: &[Some(&apply_layout)], ..Default::default()
        });
        let apply_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_exposure_apply_pipeline"), layout: Some(&apply_pipeline_layout),
            vertex: wgpu::VertexState { module: &apply_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &apply_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let apply_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_exposure_apply_bind"), layout: &apply_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: luminance_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: exposure_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_exposure_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_exposure_field_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_exposure_apply_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&apply_pipeline);
            pass.set_bind_group(0, &apply_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Compute cloth strain in compute and visualize the simulated mesh.
    #[cfg(feature = "gpu")]
    pub fn render_cloth(
        &self, runtime: &crate::cloth::ClothRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("cloth render needs positive dimensions")); }
        let settings = runtime.settings();
        let cells = settings.cols * settings.rows;
        let mut node_data = Vec::with_capacity(cells * 4);
        for node in runtime.nodes() {
            node_data.push(node.x as f32); node_data.push(node.y as f32);
            node_data.push(node.z as f32);
            node_data.push(if node.pinned { 1.0 } else { 0.0 });
        }
        let node_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cloth_nodes"), contents: bytemuck_cast(&node_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let strain_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cloth_strain"), contents: bytemuck_cast(&vec![0.0f32; cells]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut grid_params = vec![0u8; 16];
        for (index, value) in [settings.cols as f32, settings.rows as f32,
            settings.spacing as f32, 0.0].iter().enumerate() {
            grid_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let grid_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cloth_grid_params"), contents: &grid_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut view_params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            view_params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in [settings.cols as f32, settings.rows as f32,
            settings.spacing as f32, 0.0].iter().enumerate() {
            view_params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let view_uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_cloth_view_params"), contents: &view_params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let compute_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cloth_strain"),
            source: wgpu::ShaderSource::Wgsl(CLOTH_STRAIN_SHADER.into()),
        });
        let compute_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cloth_strain_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let compute_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cloth_strain_pipeline_layout"),
            bind_group_layouts: &[Some(&compute_layout)], ..Default::default()
        });
        let compute_pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("keystone_cloth_strain_pipeline"), layout: Some(&compute_pipeline_layout),
            module: &compute_shader, entry_point: Some("cs_main"),
            compilation_options: Default::default(), cache: None,
        });
        let compute_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cloth_strain_bind"), layout: &compute_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: node_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: strain_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: grid_uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let present_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_cloth_present"),
            source: wgpu::ShaderSource::Wgsl(CLOTH_PRESENT_SHADER.into()),
        });
        let present_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_cloth_present_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let present_pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_cloth_present_pipeline_layout"),
            bind_group_layouts: &[Some(&present_layout)], ..Default::default()
        });
        let present_pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_cloth_present_pipeline"), layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState { module: &present_shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &present_shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let present_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_cloth_present_bind"), layout: &present_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: strain_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: view_uniform.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_cloth_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("keystone_cloth_strain_pass"), ..Default::default()
            });
            pass.set_pipeline(&compute_pipeline);
            pass.set_bind_group(0, &compute_bind, &[]);
            pass.dispatch_workgroups(cells.div_ceil(64) as u32, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_cloth_present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&present_pipeline);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

#[cfg(feature = "gpu")]
fn destruction_cells(runtime: &crate::destruction::DestructionRuntime) -> Vec<f32> {
    let mut values = Vec::with_capacity(runtime.cells().len() * 4);
    for cell in runtime.cells() {
        values.push(cell.cx as f32); values.push(cell.cy as f32);
        values.push(cell.area as f32); values.push(cell.id as f32);
    }
    values
}

    /// Visualize screen-space GI.
    #[cfg(feature = "gpu")]
    pub fn render_screen_space_gi(
        &self, runtime: &crate::screen_space_gi::ScreenSpaceGiRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("screen-space GI render needs positive dimensions")); }
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_gi_indirect"), contents: bytemuck_cast(&runtime.indirect().to_vec()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 16];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }

        let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_gi_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_gi_visualize"),
            source: wgpu::ShaderSource::Wgsl(GI_VISUALIZE_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_gi_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_gi_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_gi_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_gi_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_gi_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_gi_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }


    /// Visualize subsurface scattering.
    #[cfg(feature = "gpu")]
    pub fn render_subsurface_scattering(
        &self, runtime: &crate::subsurface_scattering::SubsurfaceRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("subsurface scattering render needs positive dimensions")); }
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_sss_diffusion"), contents: bytemuck_cast(&runtime.diffusion().to_vec()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let tint = runtime.settings().tint();
        for (index, value) in [tint[0] as f32, tint[1] as f32, tint[2] as f32, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_sss_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_sss_visualize"),
            source: wgpu::ShaderSource::Wgsl(SSS_VISUALIZE_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_sss_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_sss_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_sss_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_sss_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_sss_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_sss_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }


    /// Visualize Voronoi destruction.
    #[cfg(feature = "gpu")]
    pub fn render_destruction(
        &self, runtime: &crate::destruction::DestructionRuntime,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("Voronoi destruction render needs positive dimensions")); }
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_destruction_cells"), contents: bytemuck_cast(&Self::destruction_cells(runtime)),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut params = vec![0u8; 32];
        for (index, value) in [width as f32, height as f32, 0.0, 0.0].iter().enumerate() {
            params[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let s = runtime.settings();
        for (index, value) in [s.width() as f32, s.height() as f32, s.cell_count() as f32, 0.0].iter().enumerate() {
            params[16 + index * 4..16 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let uniform = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("keystone_destruction_params"), contents: &params,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_destruction_visualize"),
            source: wgpu::ShaderSource::Wgsl(DESTRUCTION_VISUALIZE_SHADER.into()),
        });
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_destruction_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_destruction_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)], ..Default::default()
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_destruction_pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                    write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default() }),
            primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
            multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_destruction_bind"), layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
            ],
        });
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_destruction_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_destruction_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Render a deferred viewport preview for the node-graph editor.
    #[cfg(feature = "gpu")]
    pub fn render_node_graph_preview(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        lights: &[crate::scene::DirectionalLight],
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        self.render_scene_gbuffer(
            nodes, camera, lights, crate::math3d::Vec3::new(0.2, 0.2, 0.25), width, height)
    }

    /// Render editor widget quads through the same deterministic overlay path.
    #[cfg(feature = "gpu")]
    pub fn render_editor_widgets(
        &self, mesh: &crate::editor_gizmo_render::GizmoMesh, width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        self.render_editor_gizmos(mesh, width, height)
    }

    /// Interleave mesh positions and normals for GPU vertex buffers.
    fn interleaved_vertices(mesh: &crate::geometry::MeshData) -> Vec<f32> {
        let mut vertices = Vec::with_capacity(mesh.positions.len() * 6);
        for (index, position) in mesh.positions.iter().enumerate() {
            let normal = mesh.normals.get(index).copied().unwrap_or(crate::math3d::Vec3::UP);
            vertices.extend_from_slice(&[
                position.x as f32, position.y as f32, position.z as f32,
                normal.x as f32, normal.y as f32, normal.z as f32,
            ]);
        }
        vertices
    }

    /// Draw a packed instance stream in a single GPU draw call.
    #[cfg(feature = "gpu")]
    /// Render instances with persistent GPU resources and no culling: the
    /// caller controls exactly which instances are submitted.
    pub fn render_instances(
        &self, mesh: &crate::geometry::MeshData, models: &[f32],
        camera: &crate::camera::PerspectiveCamera,
        light_direction: crate::math3d::Vec3,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        self.render_instances_inner(mesh, models, camera, light_direction, width, height, false)
    }

    /// Render instances after applying the pure frustum culling core. Use this
    /// when the camera may exclude a large fraction of the submitted field.
    pub fn render_instances_culled(
        &self, mesh: &crate::geometry::MeshData, models: &[f32],
        camera: &crate::camera::PerspectiveCamera,
        light_direction: crate::math3d::Vec3,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        self.render_instances_inner(mesh, models, camera, light_direction, width, height, true)
    }

    fn render_instances_inner(
        &self, mesh: &crate::geometry::MeshData, models: &[f32],
        camera: &crate::camera::PerspectiveCamera,
        light_direction: crate::math3d::Vec3,
        width: u32, height: u32, cull: bool,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;

        if models.len() % 16 != 0 || models.is_empty() {
            return Err(KeystoneError::invalid("instance stream must contain whole matrices"));
        }

        // Functional core: adaptive culling. The shell supplies camera and
        // resolution facts; the pure decision skips the full cull when its Rust
        // cost cannot be repaid by the GPU work it saves.
        let culled = if cull {
            let frustum = crate::instance_stream::Frustum::from_camera(
                camera, width as f64 / height as f64)?;
            let fraction = crate::instance_stream::estimate_visible_fraction(models, frustum, 256);
            let worthwhile = crate::instance_stream::should_cull(
                models.len() / 16, width as u64 * height as u64, fraction,
            );
            {
                let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if worthwhile { cache.stats.cull_decisions_yes += 1; }
                else { cache.stats.cull_decisions_no += 1; }
            }
            if worthwhile {
                Some(crate::instance_stream::cull_models_frustum(models, frustum))
            } else {
                None
            }
        } else {
            None
        };
        let visible: &[f32] = culled.as_deref().unwrap_or(models);
        if visible.is_empty() {
            return Err(KeystoneError::invalid("no instances inside the view frustum"));
        }
        let count = visible.len() / 16;
        let mesh_key = MeshKey::of(mesh);

        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let rebuild = cache.instanced.as_ref().map_or(true, |entry| {
            entry.mesh_key != mesh_key
                || !entry.targets.matches(width, height)
                || entry.instance_capacity < count
        });
        if rebuild { cache.stats.pipeline_builds += 1; } else { cache.stats.pipeline_hits += 1; }

        if rebuild {
            let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("keystone_instanced"), source: wgpu::ShaderSource::Wgsl(INSTANCED_SHADER.into()),
            });
            let bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("keystone_instanced_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false,
                        min_binding_size: None,
                    }, count: None,
                }],
            });
            let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("keystone_instanced_pipeline_layout"),
                bind_group_layouts: &[Some(&bind_layout)], immediate_size: 0,
            });
            let color_format = wgpu::TextureFormat::Rgba8Unorm;
            let depth_format = wgpu::TextureFormat::Depth24Plus;
            let mut attributes = vec![
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            ];
            for location in 3u32..7u32 {
                attributes.push(wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: ((location - 3) as u64) * 16, shader_location: location,
                });
            }
            let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("keystone_instanced_pipeline"), layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader, entry_point: Some("vs_main"),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout {
                            array_stride: 32, step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &attributes[..3],
                        }),
                        Some(wgpu::VertexBufferLayout {
                            array_stride: 64, step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &attributes[3..],
                        }),
                    ],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader, entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format, blend: None, write_mask: wgpu::ColorWrites::ALL,
                    })], compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format, depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
            });

            let interleaved = mesh.interleaved();
            let mut vertices = Vec::new();
            for index in 0..mesh.vertex_count() {
                for value in interleaved.iter().skip(index * 11).take(8) {
                    vertices.extend_from_slice(&(*value as f32).to_le_bytes());
                }
            }
            let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
            let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_instanced_vertices"), contents: &vertices,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_instanced_indices"), contents: bytemuck_cast(&indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
            let instance_capacity = count.max(1);
            let uniform_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_instanced_uniform"),
                contents: bytemuck_cast(&[0f32; 48]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let instance_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("keystone_instanced_models"),
                size: (instance_capacity * 64) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("keystone_instanced_bind"), layout: &bind_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() }],
            });
            cache.instanced = Some(InstancedCache {
                pipeline, bind_group, uniform_buffer, vertex_buffer, index_buffer,
                instance_buffer, instance_capacity, index_count: indices.len() as u32,
                mesh_key, targets: TargetCache::new(&self.device, width, height),
            });
        }

        let entry = cache.instanced.as_ref().expect("cache built above");
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let mut uniform = [0f32; 48];
        for (slot, value) in view_projection.m.iter().enumerate() { uniform[slot] = *value as f32; }
        let direction = light_direction.normalized();
        uniform[16] = direction.x as f32;
        uniform[17] = direction.y as f32;
        uniform[18] = direction.z as f32;
        uniform[20] = 0.5; uniform[21] = 0.7; uniform[22] = 0.9; uniform[23] = 1.0;
        self.queue.write_buffer(&entry.uniform_buffer, 0, bytemuck_cast(&uniform));
        self.queue.write_buffer(&entry.instance_buffer, 0, bytemuck_cast(&visible));

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_instanced_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_instanced_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &entry.targets.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &entry.targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&entry.pipeline);
            pass.set_bind_group(0, &entry.bind_group, &[]);
            pass.set_vertex_buffer(0, entry.vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, entry.instance_buffer.slice(..));
            pass.set_index_buffer(entry.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..entry.index_count, 0, 0..count as u32);
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&entry.targets.color, width, height)
    }

    /// Render authored content nodes with textured PBR. Shader, pipeline,
    /// bind group, texture, sampler, geometry buffers and render targets are
    /// persistent; only the uniform buffer is rewritten per frame.
    #[cfg(feature = "gpu")]
    pub fn render_content_scene(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        light: crate::scene::DirectionalLight,
        texture: &crate::texture::TextureData,
        animation_frame: usize,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;

        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }

        let (opaque, transparent) = Self::partition_scene_nodes(nodes, camera.position)?;
        let mut vertices = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for node in opaque {
            let mesh = node.mesh.as_ref().ok_or_else(|| {
                KeystoneError::invalid("content draw requires a mesh")
            })?;
            let interleaved = mesh.interleaved();
            let base = vertices.len() / 8;
            for index in 0..mesh.vertex_count() {
                let slot = index * 11;
                for value in interleaved.iter().skip(slot).take(8) {
                    vertices.extend_from_slice(&(*value as f32).to_le_bytes());
                }
            }
            indices.extend(mesh.indices.iter().map(|index| base as u32 + *index as u32));
        }
        let mut transparent_vertices = Vec::new();
        let mut transparent_indices: Vec<u32> = Vec::new();
        for node in transparent {
            let mesh = node.mesh.as_ref().ok_or_else(|| {
                KeystoneError::invalid("transparent content draw requires a mesh")
            })?;
            let opacity = node.material.map(|material| material.opacity).unwrap_or(1.0);
            let interleaved = mesh.interleaved();
            let base = transparent_vertices.len() / 36;
            for index in 0..mesh.vertex_count() {
                let slot = index * 11;
                for value in interleaved[slot..slot + 8].iter().copied()
                    .chain(std::iter::once(opacity)) {
                    transparent_vertices.extend_from_slice(&(value as f32).to_le_bytes());
                }
            }
            transparent_indices.extend(mesh.indices.iter().map(|index| base as u32 + *index as u32));
        }
        let geometry_key = GeometryKey {
            vertices: vertices.len() / 8 + transparent_vertices.len() / 36,
            indices: indices.len() + transparent_indices.len(),
            hash: stable_hash(&vertices) ^ stable_hash(&indices)
                ^ stable_hash(&transparent_vertices) ^ stable_hash(&transparent_indices),
        };
        let texture_key = TextureKey::of(texture);

        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let rebuild = cache.content.as_ref().map_or(true, |entry| {
            entry.geometry_key != geometry_key
                || entry.texture_key != texture_key
                || !entry.targets.matches(width, height)
        });
        if rebuild { cache.stats.pipeline_builds += 1; } else { cache.stats.pipeline_hits += 1; }

        if rebuild {
            let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("keystone_content"), source: wgpu::ShaderSource::Wgsl(PBR_TEXTURED_SHADER.into()),
            });
            let transparent_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("keystone_content_transparent"),
                source: wgpu::ShaderSource::Wgsl(PBR_TEXTURED_TRANSPARENT_SHADER.into()),
            });
            let bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("keystone_content_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false,
                            min_binding_size: None,
                        }, count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
                        }, count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None,
                    },
                ],
            });
            let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("keystone_content_pipeline_layout"),
                bind_group_layouts: &[Some(&bind_layout)], immediate_size: 0,
            });
            let opaque_targets = [Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let transparent_targets = [Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let opaque_attributes = [
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            ];
            let transparent_attributes = [
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32, offset: 32, shader_location: 3 },
            ];
            let make_pipeline = |module: &wgpu::ShaderModule, targets: &[Option<wgpu::ColorTargetState>], depth_write: bool, stride: u64, attributes: &[wgpu::VertexAttribute]| {
                self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("keystone_content_pipeline"), layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module, entry_point: Some("vs_main"),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: stride, step_mode: wgpu::VertexStepMode::Vertex,
                            attributes,
                        })],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module, entry_point: Some("fs_main"),
                        targets, compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth24Plus, depth_write_enabled: Some(depth_write),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(), bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(), multiview_mask: None, cache: None,
                })
            };
            let pipeline = make_pipeline(&shader, &opaque_targets, true, 32, &opaque_attributes);
            let transparent_pipeline = make_pipeline(
                &transparent_shader, &transparent_targets, false, 36, &transparent_attributes,
            );

            let texture_gpu = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("keystone_content_texture"),
                size: wgpu::Extent3d {
                    width: texture.width as u32, height: texture.height as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let bytes_per_row = (texture.width * 4) as u32;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture_gpu, mip_level: 0, origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &texture.rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: None },
                wgpu::Extent3d {
                    width: texture.width as u32, height: texture.height as u32,
                    depth_or_array_layers: 1,
                },
            );
            let texture_view = texture_gpu.create_view(&wgpu::TextureViewDescriptor::default());
            let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let uniform_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_content_uniform"),
                contents: bytemuck_cast(&[0f32; 64]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("keystone_content_bind"), layout: &bind_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&texture_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            });
            let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_content_vertices"),
                contents: if vertices.is_empty() { bytemuck_cast(&[0f32; 8]) } else { &vertices },
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_content_indices"),
                contents: if indices.is_empty() { bytemuck_cast(&[0u32]) } else { bytemuck_cast(&indices) },
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
            let transparent_vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_content_transparent_vertices"),
                contents: if transparent_vertices.is_empty() { bytemuck_cast(&[0f32; 9]) } else { &transparent_vertices },
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
            let transparent_index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("keystone_content_transparent_indices"),
                contents: if transparent_indices.is_empty() { bytemuck_cast(&[0u32]) } else { bytemuck_cast(&transparent_indices) },
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
            cache.content = Some(ContentCache {
                pipeline, transparent_pipeline,
                bind_group, uniform_buffer, texture: texture_gpu, texture_view, sampler,
                texture_key, vertex_buffer, index_buffer,
                index_count: indices.len() as u32,
                transparent_vertex_buffer, transparent_index_buffer,
                transparent_index_count: transparent_indices.len() as u32,
                geometry_key,
                targets: TargetCache::new(&self.device, width, height),
            });
        }

        let entry = cache.content.as_ref().expect("cache built above");
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let mut uniform = [0f32; 64];
        for (slot, value) in view_projection.m.iter().enumerate() { uniform[slot] = *value as f32; }
        let angle = animation_frame as f64 * 0.25;
        let rotation = Mat4::rotation_y(angle);
        for (slot, value) in rotation.m.iter().enumerate() { uniform[16 + slot] = *value as f32; }
        uniform[32] = 0.85;
        uniform[33] = 0.85;
        uniform[34] = 0.9;
        uniform[35] = 0.1;
        uniform[39] = 0.55;
        uniform[40] = camera.position.x as f32;
        uniform[41] = camera.position.y as f32;
        uniform[42] = camera.position.z as f32;
        let direction = light.direction.normalized();
        uniform[44] = -direction.x as f32;
        uniform[45] = -direction.y as f32;
        uniform[46] = -direction.z as f32;
        uniform[47] = light.intensity as f32;
        uniform[48] = light.color.x as f32;
        uniform[49] = light.color.y as f32;
        uniform[50] = light.color.z as f32;
        uniform[51] = 1.0;
        uniform[56] = 1.0;
        self.queue.write_buffer(&entry.uniform_buffer, 0, bytemuck_cast(&uniform));

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_content_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_content_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &entry.targets.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &entry.targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_bind_group(0, &entry.bind_group, &[]);
            if entry.index_count > 0 {
                pass.set_pipeline(&entry.pipeline);
                pass.set_vertex_buffer(0, entry.vertex_buffer.slice(..));
                pass.set_index_buffer(entry.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..entry.index_count, 0, 0..1);
            }
            if entry.transparent_index_count > 0 {
                pass.set_pipeline(&entry.transparent_pipeline);
                pass.set_vertex_buffer(0, entry.transparent_vertex_buffer.slice(..));
                pass.set_index_buffer(entry.transparent_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..entry.transparent_index_count, 0, 0..1);
            }
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&entry.targets.color, width, height)
    }

    /// Render a skinned mesh with the GPU bone palette. The pipeline, bind
    /// group, uniform and bone buffers are persistent; only their contents are
    /// rewritten per call.
    #[cfg(feature = "gpu")]
    pub fn render_skinned_mesh(
        &self, mesh: &crate::geometry::MeshData, bones: &crate::gpu_skinning::BonePalette,
        camera: &crate::camera::PerspectiveCamera,
        base_color: crate::math3d::Vec3,
        light_direction: crate::math3d::Vec3,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        if !mesh.skinned() {
            return Err(KeystoneError::invalid("skinned render needs a skinned mesh"));
        }
        let bone_data = bones.pack();
        let resources = self.skinned_resources(bytemuck_cast(&bone_data));
        let target = self.shared_target(width, height);
        let view_projection = camera.view_projection(width as f64 / height as f64)?;

        let mut uniform = [0f32; 64];
        for (slot, value) in view_projection.m.iter().enumerate() { uniform[slot] = *value as f32; }
        for (slot, value) in Mat4::identity().m.iter().enumerate() { uniform[16 + slot] = *value as f32; }
        uniform[32] = base_color.x as f32;
        uniform[33] = base_color.y as f32;
        uniform[34] = base_color.z as f32;
        uniform[35] = 1.0;
        let direction = light_direction.normalized();
        uniform[36] = direction.x as f32;
        uniform[37] = direction.y as f32;
        uniform[38] = direction.z as f32;
        self.queue.write_buffer(&resources.uniform, 0, bytemuck_cast(&uniform));
        self.queue.write_buffer(&resources.bones, 0, bytemuck_cast(&bone_data));

        let interleaved = mesh.interleaved_skinned()?;
        let mut vertices = Vec::with_capacity(mesh.vertex_count() * 76);
        let influence_base = mesh.vertex_count() * 11;
        for index in 0..mesh.vertex_count() {
            for slot in 0..11 {
                let value = interleaved[index * 11 + slot] as f32;
                vertices.extend_from_slice(&value.to_le_bytes());
            }
            let influence = influence_base + index * MAX_SKIN_INFLUENCES * 2;
            for slot in 0..MAX_SKIN_INFLUENCES {
                let joint = interleaved[influence + slot] as u32;
                vertices.extend_from_slice(&joint.to_le_bytes());
            }
            for slot in 0..MAX_SKIN_INFLUENCES {
                let weight = interleaved[influence + MAX_SKIN_INFLUENCES + slot] as f32;
                vertices.extend_from_slice(&weight.to_le_bytes());
            }
        }
        let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
        let key = stable_hash(&vertices) ^ stable_hash(&indices);
        let geometry = self.cached_geometry(key, &vertices, &indices);

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_skinned_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_skinned_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&resources.pipeline);
            pass.set_bind_group(0, &resources.bind_group, &[]);
            pass.set_vertex_buffer(0, geometry.vertex.slice(..));
            pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..geometry.index_count, 0, 0..1);
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Render authored meshes with the Cook-Torrance PBR pipeline.
    ///
    /// Material parameters, lights and tone mapping come from `pbr` so the CPU
    /// reference and the WGSL shader share one specification. All GPU resources
    /// come from the persistent pool; only per-node uniforms are written.
    #[cfg(feature = "gpu")]
    pub fn render_scene_pbr(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        light: crate::scene::DirectionalLight,
        ambient: crate::math3d::Vec3,
        tone: crate::pbr::ToneMapping,
        exposure: f64,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let bundle = self.pipeline_bundle(
            "pbr", PBR_SHADER,
            &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(512),
                }, count: None,
            }],
            24,
            vec![
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
            ],
            (512 * nodes.len().max(1)) as u64, Some(512), true, Some("fs_main"),
        );
        let target = self.shared_target(width, height);
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let (opaque, transparent) = Self::partition_scene_nodes(nodes, camera.position)?;

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_pbr_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_pbr_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&bundle.pipeline);
            let draw_node = |pass: &mut wgpu::RenderPass<'_>, node: &Node, slot: usize| -> Result<()> {
                let mesh = node.mesh.as_ref().ok_or_else(|| {
                    KeystoneError::invalid("PBR draw requires a mesh")
                })?;
                let world = node.world_matrix(Mat4::identity())?;
                let mvp = view_projection * world;
                let surface = node.material
                    .map(|material| crate::pbr::Surface::from_material(&material))
                    .transpose()?
                    .unwrap_or(crate::pbr::Surface::new(
                        Vec3::new(0.8, 0.8, 0.85), 0.0, 0.7, Vec3::ZERO,
                    )?);
                let uniforms = crate::pbr::PbrUniforms::new(
                    surface, camera.position, light.direction * -1.0,
                )?.with_tone(tone, exposure)?;
                let mut packed = uniforms.pack();
                for (slot, value) in mvp.m.iter().enumerate() { packed[slot] = *value as f32; }
                for (slot, value) in world.m.iter().enumerate() { packed[16 + slot] = *value as f32; }
                packed[48] = light.color.x as f32;
                packed[49] = light.color.y as f32;
                packed[50] = light.color.z as f32;
                packed[52] = ambient.x as f32;
                packed[53] = ambient.y as f32;
                packed[54] = ambient.z as f32;
                let offset = (slot * 512) as u64;
                self.queue.write_buffer(&bundle.uniform, offset, bytemuck_cast(&packed));
                pass.set_bind_group(0, &bundle.bind_group, &[(offset as u32)]);

                let vertices = Self::interleaved_vertices(mesh);
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
                Ok(())
            };
            let opaque_len = opaque.len();
            for (slot, node) in opaque.into_iter().enumerate() {
                draw_node(&mut pass, node, slot)?;
            }
            pass.set_pipeline(&bundle.transparent_pipeline);
            for (slot, node) in transparent.into_iter().enumerate() {
                draw_node(&mut pass, node, opaque_len + slot)?;
            }
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    fn partition_scene_nodes<'a>(
        nodes: &[&'a Node],
        camera_position: Vec3,
    ) -> Result<(Vec<&'a Node>, Vec<&'a Node>)> {
        let mut opaque = Vec::new();
        let mut transparent = Vec::new();
        for (order, node) in nodes.iter().copied().enumerate() {
            if !node.visible { continue; }
            let Some(mesh) = &node.mesh else { continue; };
            let opacity = node.material.map(|material| material.opacity).unwrap_or(1.0);
            if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                return Err(KeystoneError::invalid("material opacity must be finite and within [0, 1]"));
            }
            if opacity == 0.0 { continue; }
            if opacity == 1.0 {
                opaque.push(node);
            } else {
                let world = node.world_matrix(Mat4::identity())?;
                let (low, high) = mesh.bounds()?;
                let center = world.transform_point((low + high) * 0.5)?;
                transparent.push(((center - camera_position).length_squared(), order, node));
            }
        }
        transparent.sort_by(|left, right| {
            right.0.total_cmp(&left.0).then_with(|| left.1.cmp(&right.1))
        });
        Ok((opaque, transparent.into_iter().map(|(_, _, node)| node).collect()))
    }

    /// Render authored scene meshes with directional + ambient lighting.
    /// Uses the shared persistent pipeline, uniform, geometry and target pool.
    #[cfg(feature = "gpu")]
    pub fn render_scene_lit(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera,
        light: crate::scene::DirectionalLight,
        ambient: crate::math3d::Vec3,
        width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let bundle = self.pipeline_bundle(
            "lit", LIT_SCENE_SHADER,
            &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                    min_binding_size: None,
                }, count: None,
            }],
            24,
            vec![
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
            ],
            (256 * nodes.len().max(1)) as u64, Some(128), true, Some("fs_main"),
        );
        let target = self.shared_target(width, height);
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let direction = light.direction.normalized();
        let intensity = if light.intensity.is_finite() { light.intensity } else { 1.0 };
        let (opaque, transparent) = Self::partition_scene_nodes(nodes, camera.position)?;

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_lit_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_lit_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&bundle.pipeline);
            let draw_node = |pass: &mut wgpu::RenderPass<'_>, node: &Node, slot: usize| -> Result<()> {
                let mesh = node.mesh.as_ref().ok_or_else(|| {
                    KeystoneError::invalid("scene draw requires a mesh")
                })?;
                let world = node.world_matrix(Mat4::identity())?;
                let mvp = view_projection * world;
                let mut uniform = [0f32; 32];
                for (slot, value) in mvp.m.iter().enumerate() { uniform[slot] = *value as f32; }
                let (color, opacity) = node.material.map(|material| (material.color, material.opacity))
                    .unwrap_or((crate::math3d::Vec3::new(0.8, 0.8, 0.85), 1.0));
                uniform[16..20].copy_from_slice(&[color.x as f32, color.y as f32, color.z as f32, opacity as f32]);
                uniform[20..24].copy_from_slice(&[
                    direction.x as f32, direction.y as f32, direction.z as f32, intensity as f32,
                ]);
                uniform[24..28].copy_from_slice(&[
                    ambient.x as f32, ambient.y as f32, ambient.z as f32, 0.0,
                ]);
                let offset = (slot * 256) as u64;
                self.queue.write_buffer(&bundle.uniform, offset, bytemuck_cast(&uniform));
                pass.set_bind_group(0, &bundle.bind_group, &[(slot * 256) as u32]);

                let mut vertices = Vec::with_capacity(mesh.positions.len() * 6);
                for (index, position) in mesh.positions.iter().enumerate() {
                    vertices.extend_from_slice(&[
                        position.x as f32, position.y as f32, position.z as f32,
                        mesh.normals.get(index).map(|n| n.x as f32).unwrap_or(0.0),
                        mesh.normals.get(index).map(|n| n.y as f32).unwrap_or(0.0),
                        mesh.normals.get(index).map(|n| n.z as f32).unwrap_or(1.0),
                    ]);
                }
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
                Ok(())
            };
            let opaque_len = opaque.len();
            for (slot, node) in opaque.into_iter().enumerate() {
                draw_node(&mut pass, node, slot)?;
            }
            pass.set_pipeline(&bundle.transparent_pipeline);
            for (slot, node) in transparent.into_iter().enumerate() {
                draw_node(&mut pass, node, opaque_len + slot)?;
            }
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    /// Render authored scene meshes offscreen with the GPU and read back RGBA.
    ///
    /// The pipeline, uniform buffer, geometry buffers and render targets come
    /// from the shared persistent pool; only per-node matrices are written.
    pub fn render_scene(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera, width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let bundle = self.pipeline_bundle(
            "scene", SCENE_SHADER,
            &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true,
                    min_binding_size: None,
                }, count: None,
            }],
            12,
            vec![wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0,
            }],
            (256 * nodes.len().max(1)) as u64, Some(96), true, Some("fs_main"),
        );
        let target = self.shared_target(width, height);
        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let (opaque, transparent) = Self::partition_scene_nodes(nodes, camera.position)?;

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_scene_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }), stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&bundle.pipeline);
            let draw_node = |pass: &mut wgpu::RenderPass<'_>, node: &Node, slot: usize| -> Result<()> {
                let mesh = node.mesh.as_ref().ok_or_else(|| {
                    KeystoneError::invalid("scene draw requires a mesh")
                })?;
                let world = node.world_matrix(Mat4::identity())?;
                let model_view_projection = view_projection * world;
                let mut uniform = [0f32; 24];
                for (slot, value) in model_view_projection.m.iter().enumerate() {
                    uniform[slot] = *value as f32;
                }
                let (color, opacity) = node.material.map(|material| (material.color, material.opacity))
                    .unwrap_or((crate::math3d::Vec3::new(0.8, 0.8, 0.85), 1.0));
                uniform[16] = color.x as f32;
                uniform[17] = color.y as f32;
                uniform[18] = color.z as f32;
                uniform[19] = opacity as f32;
                let offset = (slot * 256) as u64;
                self.queue.write_buffer(&bundle.uniform, offset, bytemuck_cast(&uniform));
                pass.set_bind_group(0, &bundle.bind_group, &[(slot * 256) as u32]);

                let vertices: Vec<f32> = mesh.positions.iter()
                    .flat_map(|position| [position.x as f32, position.y as f32, position.z as f32])
                    .collect();
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let key = stable_hash(&vertices) ^ stable_hash(&indices);
                let geometry = self.cached_geometry(key, bytemuck_cast(&vertices), &indices);
                pass.set_vertex_buffer(0, geometry.vertex.slice(..));
                pass.set_index_buffer(geometry.index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..geometry.index_count, 0, 0..1);
                Ok(())
            };
            let opaque_len = opaque.len();
            for (slot, node) in opaque.into_iter().enumerate() {
                draw_node(&mut pass, node, slot)?;
            }
            pass.set_pipeline(&bundle.transparent_pipeline);
            for (slot, node) in transparent.into_iter().enumerate() {
                draw_node(&mut pass, node, opaque_len + slot)?;
            }
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }

    fn read_texture_rgba(&self, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>> {
        let bytes_per_row = ((width * 4 + 255) / 256) * 256;
        let needed = (bytes_per_row * height) as u64;

        // One lock for the whole copy/map/read/unmap cycle. This is a dedicated
        // mutex, never `self.cache` (callers hold that guard across this call),
        // and it serialises readbacks so the single buffer is never mapped twice.
        let mut readback = self.readback.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let rebuild = readback.buffer.as_ref().map_or(true, |buffer| buffer.size() < needed);
        if rebuild {
            readback.buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("keystone_readback"),
                size: needed,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            readback.builds += 1;
        } else {
            readback.reuses += 1;
        }
        let buffer = readback.buffer.as_ref().expect("readback buffer built above");

        // Copy straight into the reusable MAP_READ buffer: no second allocation
        // and no second buffer-to-buffer copy (the old DownloadBuffer path did
        // both). Submit first, then map, so the map observes the finished copy.
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture, mip_level: 0, origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        // Keep the same bounded GPU sync as before: poll with a Wait until the
        // map callback fires. Deterministic, no spin without a blocking wait.
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU readback failed"))?;
                break;
            }
        }

        // Pre-sized destination with row-wise chunked copies: one indexed
        // write per channel instead of two million `extend_from_slice` calls.
        // Read directly from the mapped view (no intermediate 8 MB Vec copy).
        let mut rgb = vec![0u8; (width * height * 3) as usize];
        {
            let view = buffer.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU readback map failed"))?;
            let raw = view.as_ref();
            let row_stride = bytes_per_row as usize;
            let out_stride = width as usize * 3;
            for (row, out) in raw.chunks_exact(row_stride).zip(rgb.chunks_exact_mut(out_stride)) {
                for (source, target) in row.chunks_exact(4).zip(out.chunks_exact_mut(3)) {
                    target[0] = source[0];
                    target[1] = source[1];
                    target[2] = source[2];
                }
            }
        } // drop the view before unmapping
        buffer.unmap();
        Ok(rgb)
    }

    /// Render one path and apply a `PostPass` to its packed RGB readback.
    ///
    /// The render closure is the I/O edge (GPU commands, blocking readback);
    /// the post pass's anti-alias decision is the pure `fxaa` core.
    #[cfg(feature = "gpu")]
    pub fn render_with_post<F>(
        &self,
        post: &crate::gpu_passes::PostPass,
        width: u32,
        height: u32,
        render: F,
    ) -> Result<Vec<u8>>
    where
        F: FnOnce() -> Result<Vec<u8>>,
    {
        let pixels = render()?;
        post.apply_fxaa(&pixels, width as usize, height as usize)
    }

    /// Write the begin timestamp inside the render pass, after host-side culling
    /// and resource preparation and before any draw commands.
    fn stamp_gpu_begin(&self, pass: &mut wgpu::RenderPass<'_>) {
        let timestamp = self.timestamp.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(scope) = timestamp.as_ref() else { return; };
        if !scope.began.swap(true, std::sync::atomic::Ordering::SeqCst) {
            pass.write_timestamp(&scope.query_set, 0);
        }
    }

    /// Write the end timestamp inside the render pass after all draw commands.
    fn stamp_gpu_end(&self, pass: &mut wgpu::RenderPass<'_>) {
        let timestamp = self.timestamp.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(scope) = timestamp.as_ref() else { return; };
        if !scope.ended.swap(true, std::sync::atomic::Ordering::SeqCst) {
            pass.write_timestamp(&scope.query_set, 1);
        }
    }

    /// GPU execution time of one instrumented device render call.
    ///
    /// Both timestamps are written by the render method inside its render pass,
    /// around the draw commands and before readback. Host culling, resource
    /// preparation, polling, row conversion and later work cannot enter the
    /// result. Values are converted with the queue's timestamp period, and an
    /// uninstrumented closure is rejected instead of reporting a misleading
    /// host-side interval.
    #[cfg(feature = "gpu")]
    pub fn gpu_time_ms<F, T>(&self, render: F) -> Result<f64>
    where
        F: FnOnce() -> Result<T>,
    {
        if !self.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return Err(KeystoneError::invalid(
                "GPU timestamp queries are not supported by this adapter"));
        }
        let scope = std::sync::Arc::new(TimestampScope {
            query_set: self.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("keystone_gpu_time"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("keystone_gpu_time_resolve"),
                size: 16,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            read: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("keystone_gpu_time_read"),
                size: 16,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            began: std::sync::atomic::AtomicBool::new(false),
            ended: std::sync::atomic::AtomicBool::new(false),
        });
        {
            let mut timestamp = self.timestamp.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if timestamp.is_some() {
                return Err(KeystoneError::invalid("another GPU timestamp measurement is active"));
            }
            *timestamp = Some(scope.clone());
        }
        let result = render();
        let scope = self.timestamp.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
            .take().ok_or_else(|| KeystoneError::invalid("GPU timestamp scope was lost"))?;
        result?;
        if !scope.began.load(std::sync::atomic::Ordering::SeqCst)
            || !scope.ended.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(KeystoneError::invalid("render closure did not emit GPU begin/end timestamps"));
        }

        let mut end = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        end.resolve_query_set(&scope.query_set, 0..2, &scope.resolve, 0);
        end.copy_buffer_to_buffer(&scope.resolve, 0, &scope.read, 0, 16);
        self.queue.submit(std::iter::once(end.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        scope.read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                result.map_err(|_| KeystoneError::invalid("GPU timestamp readback failed"))?;
                break;
            }
        }
        let nanos = {
            let view = scope.read.get_mapped_range(..)
                .map_err(|_| KeystoneError::invalid("GPU timestamp map failed"))?;
            let begin = u64::from_le_bytes(view[0..8].try_into().unwrap_or_default());
            let end = u64::from_le_bytes(view[8..16].try_into().unwrap_or_default());
            end.saturating_sub(begin)
        };
        scope.read.unmap();
        Ok(nanos as f64 * self.queue.get_timestamp_period() as f64 / 1_000_000.0)
    }

    /// Render one colored triangle offscreen and read back RGBA pixels.
    /// Render one colored triangle offscreen, reusing the pipeline and target
    /// from the shared persistent resource pool.
    pub fn render_triangle(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let pipeline = {
            let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(pipeline) = cache.triangle_pipeline.clone() {
                cache.stats.pipeline_hits += 1;
                pipeline
            } else {
                let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("keystone_triangle"),
                    source: wgpu::ShaderSource::Wgsl(TRIANGLE_SHADER.into()),
                });
                let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("keystone_triangle_layout"),
                    bind_group_layouts: &[], immediate_size: 0,
                });
                let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("keystone_triangle_pipeline"), layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader, entry_point: Some("vs_main"),
                        buffers: &[], compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader, entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba8Unorm, blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })], compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(), depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None, cache: None,
                });
                cache.triangle_pipeline = Some(pipeline.clone());
                cache.stats.pipeline_builds += 1;
                pipeline
            }
        };
        let target = self.shared_target(width, height);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_triangle_encoder"),
        });
        {
            let mut pass = timed_render_pass!(self, &mut encoder, {
                label: Some("keystone_triangle_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.1, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.draw(0..3, 0..1);
            self.stamp_gpu_end(&mut pass);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&target.color, width, height)
    }
}

/// Orthographic projection using WebGPU depth convention (z in `[0, 1]`).
/// `Mat4::orthographic` uses the OpenGL `[-1, 1]` convention and would clip the
/// entire light view in wgpu.
#[cfg(feature = "gpu")]
fn webgpu_orthographic(
    left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64,
) -> Result<crate::math3d::Mat4> {
    if left >= right || bottom >= top || near <= 0.0 || far <= near {
        return Err(KeystoneError::invalid("invalid orthographic bounds"));
    }
    Ok(crate::math3d::Mat4::new([
        2.0 / (right - left), 0.0, 0.0, 0.0,
        0.0, 2.0 / (top - bottom), 0.0, 0.0,
        0.0, 0.0, 1.0 / (near - far), 0.0,
        -(right + left) / (right - left), -(top + bottom) / (top - bottom),
        near / (near - far), 1.0,
    ]))
}

/// View a slice of plain numeric values as bytes for GPU buffer uploads.
/// Only used with `f32`/`u32`, which have no padding or invalid bit patterns.
#[cfg(feature = "gpu")]
fn bytemuck_cast<T: Copy>(values: &[T]) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(values.as_ptr() as *const u8, std::mem::size_of_val(values))
    }
}

#[cfg(feature = "gpu")]
const PBR_SHADER: &str = include_str!("../assets/shaders/pbr.wgsl");
const PBR_IBL_SHADER: &str = include_str!("../assets/shaders/pbr_ibl.wgsl");
const VIRTUAL_TEXTURE_SHADER: &str = include_str!("../assets/shaders/virtual_texture.wgsl");
const PARTICLES_COMPUTE_SHADER: &str = include_str!("../assets/shaders/particles_compute.wgsl");
const PARTICLES_RENDER_SHADER: &str = include_str!("../assets/shaders/particles_render.wgsl");
const HIZ_CULL_SHADER: &str = include_str!("../assets/shaders/hiz_cull.wgsl");
const HIZ_DRAW_SHADER: &str = include_str!("../assets/shaders/hiz_draw.wgsl");
const INDIRECT_ARGS_SHADER: &str = include_str!("../assets/shaders/indirect_args.wgsl");
const INDIRECT_DRAW_SHADER: &str = include_str!("../assets/shaders/indirect_draw.wgsl");
const CLIPMAP_LOD_SHADER: &str = include_str!("../assets/shaders/clipmap_lod.wgsl");
const CLIPMAP_RENDER_SHADER: &str = include_str!("../assets/shaders/clipmap_render.wgsl");
const VSM_CULL_SHADER: &str = include_str!("../assets/shaders/vsm_cull.wgsl");
const VSM_DEPTH_SHADER: &str = include_str!("../assets/shaders/vsm_depth.wgsl");
const VSM_APPLY_SHADER: &str = include_str!("../assets/shaders/vsm_apply.wgsl");
const TERRAIN_SPLAT_SHADER: &str = include_str!("../assets/shaders/terrain_splat.wgsl");
const OCEAN_SURFACE_SHADER: &str = include_str!("../assets/shaders/ocean_surface.wgsl");
const DECAL_PROJECT_SHADER: &str = include_str!("../assets/shaders/decal_project.wgsl");
const FOG_INTEGRATE_SHADER: &str = include_str!("../assets/shaders/fog_integrate.wgsl");
const FOG_COMPOSITE_SHADER: &str = include_str!("../assets/shaders/fog_composite.wgsl");
const SSR_TRACE_SHADER: &str = include_str!("../assets/shaders/ssr_trace.wgsl");
const SSR_COMPOSITE_SHADER: &str = include_str!("../assets/shaders/ssr_composite.wgsl");
const CONTACT_SHADOWS_SHADER: &str = include_str!("../assets/shaders/contact_shadows.wgsl");
const CONTACT_COMPOSITE_SHADER: &str = include_str!("../assets/shaders/contact_composite.wgsl");
const CLUSTER_LOD_SHADER: &str = include_str!("../assets/shaders/cluster_lod.wgsl");
const CLUSTER_DRAW_SHADER: &str = include_str!("../assets/shaders/cluster_draw.wgsl");
const PARTICLE_FORCES_SHADER: &str = include_str!("../assets/shaders/particle_forces.wgsl");
const PARTICLE_FORCE_DRAW_SHADER: &str = include_str!("../assets/shaders/particle_force_draw.wgsl");
const TAA_RESOLVE_SHADER: &str = include_str!("../assets/shaders/taa_resolve.wgsl");
const TAA_PRESENT_SHADER: &str = include_str!("../assets/shaders/taa_present.wgsl");
const MOTION_GENERATE_SHADER: &str = include_str!("../assets/shaders/motion_generate.wgsl");
const MOTION_PRESENT_SHADER: &str = include_str!("../assets/shaders/motion_present.wgsl");
const DOF_COC_SHADER: &str = include_str!("../assets/shaders/dof_coc.wgsl");
const DOF_BOKEH_SHADER: &str = include_str!("../assets/shaders/dof_bokeh.wgsl");
const AO_GENERATE_SHADER: &str = include_str!("../assets/shaders/ao_generate.wgsl");
const AO_COMPOSITE_SHADER: &str = include_str!("../assets/shaders/ao_composite.wgsl");
const BLUR_ACCUMULATE_SHADER: &str = include_str!("../assets/shaders/blur_accumulate.wgsl");
const BLUR_PRESENT_SHADER: &str = include_str!("../assets/shaders/blur_present.wgsl");
const ATMOSPHERE_GENERATE_SHADER: &str = include_str!("../assets/shaders/atmosphere_generate.wgsl");
const ATMOSPHERE_PRESENT_SHADER: &str = include_str!("../assets/shaders/atmosphere_present.wgsl");
const TONE_LUT_SHADER: &str = include_str!("../assets/shaders/tone_lut.wgsl");
const TONE_APPLY_SHADER: &str = include_str!("../assets/shaders/tone_apply.wgsl");
const CHROMATIC_GENERATE_SHADER: &str = include_str!("../assets/shaders/chromatic_generate.wgsl");
const CHROMATIC_APPLY_SHADER: &str = include_str!("../assets/shaders/chromatic_apply.wgsl");
const GRAIN_GENERATE_SHADER: &str = include_str!("../assets/shaders/grain_generate.wgsl");
const GRAIN_APPLY_SHADER: &str = include_str!("../assets/shaders/grain_apply.wgsl");
const WIND_GENERATE_SHADER: &str = include_str!("../assets/shaders/wind_generate.wgsl");
const WIND_PRESENT_SHADER: &str = include_str!("../assets/shaders/wind_present.wgsl");
const SCATTER_DRAW_SHADER: &str = include_str!("../assets/shaders/scatter_draw.wgsl");
const CLOUD_GENERATE_SHADER: &str = include_str!("../assets/shaders/cloud_generate.wgsl");
const CLOUD_PRESENT_SHADER: &str = include_str!("../assets/shaders/cloud_present.wgsl");
const COOKIE_GENERATE_SHADER: &str = include_str!("../assets/shaders/cookie_generate.wgsl");
const COOKIE_PROJECT_SHADER: &str = include_str!("../assets/shaders/cookie_project.wgsl");
const IRRADIANCE_GENERATE_SHADER: &str = include_str!("../assets/shaders/irradiance_generate.wgsl");
const IRRADIANCE_PRESENT_SHADER: &str = include_str!("../assets/shaders/irradiance_present.wgsl");
const GRADING_LUT_SHADER: &str = include_str!("../assets/shaders/grading_lut.wgsl");
const GRADING_APPLY_SHADER: &str = include_str!("../assets/shaders/grading_apply.wgsl");
const SMAA_EDGES_SHADER: &str = include_str!("../assets/shaders/smaa_edges.wgsl");
const SMAA_BLEND_SHADER: &str = include_str!("../assets/shaders/smaa_blend.wgsl");
const SHAFT_ACCUMULATE_SHADER: &str = include_str!("../assets/shaders/shaft_accumulate.wgsl");
const SHAFT_PRESENT_SHADER: &str = include_str!("../assets/shaders/shaft_present.wgsl");
const PLANAR_OFFSETS_SHADER: &str = include_str!("../assets/shaders/planar_offsets.wgsl");
const PLANAR_PROJECT_SHADER: &str = include_str!("../assets/shaders/planar_project.wgsl");
const EXPOSURE_FIELD_SHADER: &str = include_str!("../assets/shaders/exposure_field.wgsl");
const EXPOSURE_APPLY_SHADER: &str = include_str!("../assets/shaders/exposure_apply.wgsl");
const CLOTH_STRAIN_SHADER: &str = include_str!("../assets/shaders/cloth_strain.wgsl");
const CLOTH_PRESENT_SHADER: &str = include_str!("../assets/shaders/cloth_present.wgsl");
const GI_VISUALIZE_SHADER: &str = include_str!("../assets/shaders/gi_visualize.wgsl");
const SSS_VISUALIZE_SHADER: &str = include_str!("../assets/shaders/sss_visualize.wgsl");
const DESTRUCTION_VISUALIZE_SHADER: &str = include_str!("../assets/shaders/destruction_visualize.wgsl");
#[cfg(feature = "gpu")]
const GBUFFER_SHADER: &str = include_str!("../assets/shaders/gbuffer.wgsl");
#[cfg(feature = "gpu")]
const GBUFFER_LIGHTING_SHADER: &str = include_str!("../assets/shaders/gbuffer_lighting.wgsl");
#[cfg(feature = "gpu")]
const OIT_ACCUMULATE_SHADER: &str = include_str!("../assets/shaders/oit_accumulate.wgsl");
#[cfg(feature = "gpu")]
const OIT_RESOLVE_SHADER: &str = include_str!("../assets/shaders/oit_resolve.wgsl");
#[cfg(feature = "gpu")]
const GIZMO_SHADER: &str = include_str!("../assets/shaders/gizmo.wgsl");

#[cfg(feature = "gpu")]
const SKINNED_SHADER: &str = include_str!("../assets/shaders/skinned.wgsl");

#[cfg(feature = "gpu")]
const PBR_TEXTURED_SHADER: &str = include_str!("../assets/shaders/pbr_textured.wgsl");
#[cfg(feature = "gpu")]
const PBR_TEXTURED_TRANSPARENT_SHADER: &str = include_str!("../assets/shaders/pbr_textured_transparent.wgsl");

#[cfg(feature = "gpu")]
const INSTANCED_SHADER: &str = include_str!("../assets/shaders/instanced.wgsl");

#[cfg(feature = "gpu")]
const SHADOW_SHADER: &str = r"
struct Params { light_mvp: mat4x4<f32> };
@group(0) @binding(0) var<uniform> params: Params;

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return params.light_mvp * vec4<f32>(position, 1.0);
}
";

#[cfg(feature = "gpu")]
const LIT_SHADOW_SHADER: &str = r"
struct Uniforms {
    mvp: mat4x4<f32>,
    light_mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    color: vec4<f32>,
    light_dir: vec4<f32>,
    ambient: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) light_pos: vec4<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Varyings {
    var out: Varyings;
    let world = uniforms.model * vec4<f32>(position, 1.0);
    out.position = uniforms.mvp * vec4<f32>(position, 1.0);
    out.normal = normalize((uniforms.model * vec4<f32>(normal, 0.0)).xyz);
    out.light_pos = uniforms.light_mvp * world;
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let coords = in.light_pos.xyz / in.light_pos.w * 0.5 + 0.5;
    let uv = vec2<f32>(coords.x, coords.y);
    let occluded = textureSampleCompare(shadow_map, shadow_sampler, uv, coords.z - 0.003);
    let visibility = mix(1.0, occluded, uniforms.ambient.w);
    let ndl = max(dot(normalize(in.normal), -uniforms.light_dir.xyz), 0.0);
    let light = uniforms.ambient.r + uniforms.light_dir.w * ndl * visibility;
    return vec4<f32>(uniforms.color.rgb * light, uniforms.color.a);
}
";

#[cfg(feature = "gpu")]
const LIT_SHADOW_SOFT_SHADER: &str = r"
struct Uniforms {
    mvp: mat4x4<f32>,
    light_mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    color: vec4<f32>,
    light_dir: vec4<f32>,
    light_color_shadow: vec4<f32>,
    ambient: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) light_pos: vec4<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Varyings {
    var out: Varyings;
    let world = uniforms.model * vec4<f32>(position, 1.0);
    out.position = uniforms.mvp * vec4<f32>(position, 1.0);
    out.normal = normalize((uniforms.model * vec4<f32>(normal, 0.0)).xyz);
    out.light_pos = uniforms.light_mvp * world;
    return out;
}

// 3x3 percentage-closer filtering: soft penumbra at shadow boundaries.
fn soft_shadow(uv: vec2<f32>, depth: f32) -> f32 {
    let texel = 1.0 / vec2<f32>(textureDimensions(shadow_map));
    var sum = 0.0;
    for (var y: i32 = -1; y <= 1; y++) {
        for (var x: i32 = -1; x <= 1; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            sum = sum + textureSampleCompare(shadow_map, shadow_sampler, uv + offset, depth - 0.003);
        }
    }
    return sum / 9.0;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let coords = in.light_pos.xyz / in.light_pos.w * 0.5 + 0.5;
    let uv = vec2<f32>(coords.x, coords.y);
    let occluded = soft_shadow(uv, coords.z);
    let visibility = mix(1.0, occluded, uniforms.ambient.w);
    let ndl = max(dot(normalize(in.normal), -uniforms.light_dir.xyz), 0.0);
    let light = uniforms.ambient.r + uniforms.light_dir.w * ndl * visibility;
    return vec4<f32>(uniforms.color.rgb * light, uniforms.color.a);
}
";

#[cfg(feature = "gpu")]
const LIT_SCENE_SHADER: &str = r"
struct Uniforms {
    mvp: mat4x4<f32>,
    color: vec4<f32>,
    light_dir: vec4<f32>,
    ambient: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Varyings {
    var out: Varyings;
    out.position = uniforms.mvp * vec4<f32>(position, 1.0);
    out.normal = normal;
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let surface_normal = normalize(in.normal);
    let ndl = max(dot(surface_normal, -uniforms.light_dir.xyz), 0.0);
    let light = uniforms.ambient.r + uniforms.light_dir.w * ndl;
    return vec4<f32>(uniforms.color.rgb * light, uniforms.color.a);
}
";

#[cfg(feature = "gpu")]
const SCENE_SHADER: &str = r"
struct Uniforms {
    mvp: mat4x4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return uniforms.mvp * vec4<f32>(position, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return uniforms.color;
}
";

#[cfg(feature = "gpu")]
const TRIANGLE_SHADER: &str = r"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var points = array<vec2<f32>, 3>(
        vec2<f32>(-0.6, -0.6), vec2<f32>(0.6, -0.6), vec2<f32>(0.0, 0.6));
    return vec4<f32>(points[index], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.35, 0.2, 1.0);
}
";

#[cfg(feature = "gpu")]
impl GpuDevice for WgpuDevice {
    fn info(&self) -> &DeviceInfo { &self.info }

    fn create_pipeline(&mut self, _desc: &PipelineDesc) -> Result<PipelineHandle> {
        self.pipelines.clear();
        Ok(PipelineHandle { id: 1, backend: GpuBackend::Native })
    }
}

/// Enumerate devices including a native wgpu adapter when one is available.
#[cfg(feature = "gpu")]
pub fn enumerate_with_gpu() -> Vec<DeviceInfo> {
    let mut devices = enumerate();
    if let Some(device) = WgpuDevice::new() { devices.push(device.info().clone()); }
    devices
}

/// Machine-readable device report for tooling and CLI output.
pub fn report() -> Value {
    #[cfg(feature = "gpu")]
    let devices = enumerate_with_gpu();
    #[cfg(not(feature = "gpu"))]
    let devices = enumerate();
    json!({
        "schema": 1,
        "feature": "gpu",
        "devices": devices.iter().map(|device| json!({
            "name": device.name, "backend": device.backend.as_str(),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_device_is_always_available() {
        let devices = enumerate();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].backend, GpuBackend::Software);
        assert_eq!(report()["devices"][0]["backend"], "software");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_device_renders_offscreen_when_available() {
        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping hardware render check");
            return;
        };
        assert_eq!(device.info().backend, GpuBackend::Native);
        let pixels = device.render_triangle(64, 64).unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 3);
        assert!(pixels.chunks_exact(3).any(|pixel| pixel != [0, 0, 25]),
                "the triangle must differ from the cleared background");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_renders_an_authored_mesh() {
        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping scene render check");
            return;
        };
        let mut cube = crate::scene::Node::new("cube").with_id("cube-1").unwrap();
        cube.mesh = Some(crate::primitives::cube_default());
        let nodes: Vec<&crate::scene::Node> = vec![&cube];
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
        let pixels = device.render_scene(&nodes, &camera, 64, 64).unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 3);
        let distinct: std::collections::HashSet<&[u8]> = pixels.chunks_exact(3).collect();
        assert!(distinct.len() > 1, "the cube must be visible against the cleared background");
        assert!(distinct.iter().any(|color| *color == [204, 204, 217]),
                "the cube's material color must appear in the frame");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_lighting_changes_rendered_pixels() {
        use crate::scene::DirectionalLight;

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping lighting check");
            return;
        };
        let mut cube = crate::scene::Node::new("cube").with_id("cube-1").unwrap();
        cube.mesh = Some(crate::primitives::cube_default());
        let nodes: Vec<&crate::scene::Node> = vec![&cube];
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
        let direction = crate::math3d::Vec3::new(0.0, 0.0, -1.0);

        let unlit = device.render_scene_lit(
            &nodes, &camera,
            DirectionalLight::new(direction, crate::math3d::Vec3::ONE, 0.0).unwrap(),
            crate::math3d::Vec3::ZERO, 64, 64).unwrap();
        let lit = device.render_scene_lit(
            &nodes, &camera,
            DirectionalLight::new(direction, crate::math3d::Vec3::ONE, 2.0).unwrap(),
            crate::math3d::Vec3::ZERO, 64, 64).unwrap();
        assert_ne!(unlit, lit, "changing light intensity must change GPU pixels");
        assert!(lit.chunks_exact(3).any(|pixel| pixel[0] > 0),
                "the lit cube must not be black");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_shadow_pass_changes_pixels() {
        use crate::scene::DirectionalLight;

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping shadow check");
            return;
        };
        let mut floor = crate::scene::Node::new("floor").with_id("floor").unwrap();
        floor.mesh = Some(crate::primitives::plane(6.0).unwrap());
        floor.transform = crate::scene::Transform::with_position(
            crate::math3d::Vec3::new(0.0, -1.0, 0.0)).unwrap();
        let mut cube = crate::scene::Node::new("cube").with_id("cube").unwrap();
        cube.mesh = Some(crate::primitives::cube_default());
        cube.transform = crate::scene::Transform::with_position(
            crate::math3d::Vec3::new(0.0, 1.0, 0.0)).unwrap();
        let nodes: Vec<&crate::scene::Node> = vec![&floor, &cube];
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
        let light = DirectionalLight::new(
            crate::math3d::Vec3::new(-0.4, -1.0, -0.6), crate::math3d::Vec3::ONE, 2.0).unwrap();
        let ambient = crate::math3d::Vec3::new(0.2, 0.2, 0.2);

        let with_shadows = device.render_scene_shadowed(
            &nodes, &camera, light, ambient, true, false, 64, 64).unwrap();
        let without_shadows = device.render_scene_shadowed(
            &nodes, &camera, light, ambient, false, false, 64, 64).unwrap();
        assert_ne!(with_shadows, without_shadows,
                   "the shadow pass must visibly change the rendered frame");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_pbr_material_parameters_change_pixels() {
        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping PBR check");
            return;
        };
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);
        let light = crate::scene::DirectionalLight::new(
            crate::math3d::Vec3::new(0.0, 0.0, -1.0), crate::math3d::Vec3::ONE, 2.0).unwrap();

        let mut dielectric_cube = crate::scene::Node::new("cube").with_id("cube").unwrap();
        dielectric_cube.mesh = Some(crate::primitives::cube_default());
        let dielectric_nodes: Vec<&crate::scene::Node> = vec![&dielectric_cube];
        let dielectric = device.render_scene_pbr(
            &dielectric_nodes, &camera, light, crate::math3d::Vec3::ZERO,
            crate::pbr::ToneMapping::None, 1.0, 64, 64).unwrap();

        let mut metal_cube = crate::scene::Node::new("cube").with_id("cube").unwrap();
        metal_cube.mesh = Some(crate::primitives::cube_default());
        metal_cube.material = Some(crate::geometry::Material::new(
            crate::math3d::Vec3::new(0.9, 0.1, 0.1), 0.35, 32.0, 0.0,
            1.0, 0.1, crate::math3d::Vec3::ZERO,
        ).unwrap());
        let metal_nodes: Vec<&crate::scene::Node> = vec![&metal_cube];
        let metal = device.render_scene_pbr(
            &metal_nodes, &camera, light, crate::math3d::Vec3::ZERO,
            crate::pbr::ToneMapping::Aces, 1.2, 64, 64).unwrap();
        assert_ne!(dielectric, metal,
                   "PBR material parameters and tone mapping must change GPU pixels");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_skinning_palette_changes_pixels() {
        use crate::gpu_skinning::bone_palette;
        use crate::math3d::Vec3;
        use crate::scene::{Node, Transform};

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping skinning check");
            return;
        };
        let mut mesh = crate::primitives::cube_default();
        mesh.joints = vec![vec![0]; mesh.vertex_count()];
        mesh.weights = vec![vec![1.0]; mesh.vertex_count()];
        mesh.skin_joints = vec!["joint".to_string()];
        mesh.skin_inverse_bind = vec![Mat4::identity().flat()];
        let camera = crate::camera::PerspectiveCamera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0);

        let mut rest_scene = crate::scene::Scene::new("rest");
        rest_scene.add(Node::new("joint").with_id("joint").unwrap()).unwrap();
        let rest = bone_palette(&rest_scene, &mesh).unwrap();
        let rest_pixels = device.render_skinned_mesh(
            &mesh, &rest, &camera, Vec3::ONE, Vec3::new(0.0, 0.0, -1.0), 64, 64).unwrap();

        let mut moved_scene = crate::scene::Scene::new("moved");
        let mut joint = Node::new("joint").with_id("joint").unwrap();
        joint.transform = Transform::with_position(Vec3::new(1.5, 0.0, 0.0)).unwrap();
        moved_scene.add(joint).unwrap();
        let moved = bone_palette(&moved_scene, &mesh).unwrap();
        let moved_pixels = device.render_skinned_mesh(
            &mesh, &moved, &camera, Vec3::ONE, Vec3::new(0.0, 0.0, -1.0), 64, 64).unwrap();

        assert_ne!(rest_pixels, moved_pixels,
                   "moving a bone must change the GPU-skinned frame");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_content_scene_renders_with_texture_and_animation() {
        use crate::content_pipeline::{load_content_assets, load_sample_scene, sample_scene_path};
        use crate::texture::TextureData;

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping content scene check");
            return;
        };
        let scene = load_sample_scene(sample_scene_path()).unwrap();
        assert!(scene.node("hero").unwrap().animation_frames > 1);
        let content = load_content_assets(&scene).unwrap();
        assert_eq!(content.count(), scene.nodes.len());

        let nodes: Vec<&crate::scene::Node> = content.nodes.iter().collect();
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 3.0, 8.0), 0.0, 0.0);
        let light = crate::scene::DirectionalLight::new(
            crate::math3d::Vec3::new(-0.4, -1.0, -0.6), crate::math3d::Vec3::ONE, 0.35).unwrap();

        let dark = TextureData::checker(16, [0.1, 0.1, 0.1], [0.4, 0.4, 0.4], 4, "dark").unwrap();
        let bright = TextureData::checker(16, [0.9, 0.2, 0.2], [0.2, 0.2, 0.9], 4, "bright").unwrap();

        let first = device.render_content_scene(
            &nodes, &camera, light, &dark, 0, 64, 64).unwrap();
        let textured = device.render_content_scene(
            &nodes, &camera, light, &bright, 0, 64, 64).unwrap();
        let animated = device.render_content_scene(
            &nodes, &camera, light, &bright, 4, 64, 64).unwrap();

        assert_ne!(first, textured, "swapping the texture must change the rendered frame");
        assert_ne!(textured, animated, "advancing the animation must change the rendered frame");
        assert!(first.chunks_exact(3).any(|pixel| pixel != [5, 8, 15]),
                "the authored content must produce visible geometry");

        // Every authored node must visibly contribute: removing it changes pixels.
        for index in 0..nodes.len() {
            let without: Vec<&crate::scene::Node> = nodes.iter()
                .enumerate().filter(|(slot, _)| *slot != index).map(|(_, node)| *node).collect();
            let reduced = device.render_content_scene(
                &without, &camera, light, &bright, 0, 64, 64).unwrap();
            assert_ne!(reduced, textured, "node {} must appear in the authored frame",
                       nodes[index].id);
        }
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_content_scene_throughput() {
        use crate::content_pipeline::{load_content_assets, load_sample_scene, sample_scene_path};
        use crate::texture::TextureData;

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping throughput check");
            return;
        };
        let scene = load_sample_scene(sample_scene_path()).unwrap();
        let content = load_content_assets(&scene).unwrap();
        let nodes: Vec<&crate::scene::Node> = content.nodes.iter().collect();
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 3.0, 8.0), 0.0, 0.0);
        let light = crate::scene::DirectionalLight::new(
            crate::math3d::Vec3::new(-0.4, -1.0, -0.6), crate::math3d::Vec3::ONE, 0.35).unwrap();
        let texture = TextureData::checker(16, [0.1, 0.1, 0.1], [0.6, 0.6, 0.6], 4, "bench").unwrap();

        for (width, height, frames) in [(320u32, 240u32, 30u32), (1920, 1080, 3)] {
            let started = std::time::Instant::now();
            for frame in 0..frames {
                device.render_content_scene(
                    &nodes, &camera, light, &texture, frame as usize, width, height,
                ).unwrap();
            }
            let elapsed = started.elapsed().as_secs_f64();
            println!("gpu_throughput: {}x{} frames={} nodes={} fps={:.2} avg_ms={:.3}",
                     width, height, frames, nodes.len(),
                     frames as f64 / elapsed, elapsed * 1000.0 / frames as f64);
        }
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_soft_shadows_change_pixels() {
        use crate::scene::{DirectionalLight, Node, Transform};

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping soft shadow check");
            return;
        };
        let mut floor = crate::scene::Node::new("floor").with_id("floor").unwrap();
        floor.mesh = Some(crate::primitives::plane(6.0).unwrap());
        floor.transform = Transform::with_position(crate::math3d::Vec3::new(0.0, -1.0, 0.0)).unwrap();
        let mut cube = crate::scene::Node::new("cube").with_id("cube").unwrap();
        cube.mesh = Some(crate::primitives::cube_default());
        cube.transform = Transform::with_position(crate::math3d::Vec3::new(0.0, 1.0, 0.0)).unwrap();
        let nodes: Vec<&Node> = vec![&floor, &cube];
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 2.0, 6.0), 0.0, 0.0);
        let light = DirectionalLight::new(
            crate::math3d::Vec3::new(-0.4, -1.0, -0.6), crate::math3d::Vec3::ONE, 2.0).unwrap();
        let ambient = crate::math3d::Vec3::new(0.2, 0.2, 0.2);

        let hard = device.render_scene_shadowed(
            &nodes, &camera, light, ambient, true, false, 64, 64).unwrap();
        let soft = device.render_scene_shadowed(
            &nodes, &camera, light, ambient, true, true, 64, 64).unwrap();
        assert_ne!(hard, soft, "3x3 PCF soft shadows must change the penumbra pixels");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn wgpu_renders_100k_instances() {
        use crate::instance_stream::InstanceBatch;

        let Some(device) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping 100k instance check");
            return;
        };
        let batch = InstanceBatch::generate(100_000).unwrap();
        let camera = crate::camera::PerspectiveCamera::new(
            crate::math3d::Vec3::new(0.0, 5.0, 40.0), 0.0, 0.0);
        let plan = batch.select_lods(crate::math3d::Vec3::new(0.0, 5.0, 40.0), 30.0);
        let models = batch.pack_models(&plan);
        assert_eq!(models.len(), 100_000 * 16);

        let mesh = crate::primitives::cube_default();
        let light = crate::math3d::Vec3::new(0.0, -1.0, 0.0);

        let frustum = crate::instance_stream::Frustum::from_camera(&camera, 320.0 / 240.0).unwrap();
        let visible = crate::instance_stream::cull_models_frustum(&models, frustum);

        let frames = 10u32;
        for (label, culled) in [("plain", false), ("culled", true)] {
            // One warm-up frame populates the persistent GPU cache; the
            // measurement is the steady-state cost a real loop pays.
            if culled {
                device.render_instances_culled(&mesh, &models, &camera, light, 320, 240).unwrap();
            } else {
                device.render_instances(&mesh, &models, &camera, light, 320, 240).unwrap();
            }
            let started = std::time::Instant::now();
            let mut pixels = Vec::new();
            for _ in 0..frames {
                pixels = if culled {
                    device.render_instances_culled(&mesh, &models, &camera, light, 320, 240).unwrap()
                } else {
                    device.render_instances(&mesh, &models, &camera, light, 320, 240).unwrap()
                };
            }
            let elapsed = started.elapsed().as_secs_f64();
            println!("instance_throughput: mode={} instances=100000 frames={} fps={:.2} avg_ms={:.3} fine={} coarse={} frustum_culled={} frustum_visible={}",
                     label, frames, frames as f64 / elapsed, elapsed * 1000.0 / frames as f64,
                     plan.fine_count(), plan.coarse_count(),
                     100_000 - visible.len() / 16, visible.len() / 16);
            assert!(pixels.chunks_exact(3).any(|pixel| pixel != [5, 8, 15]),
                    "the 100k instance field must produce visible geometry");
        }
    }

    #[test]
    fn pipelines_get_deterministic_handles() {
        let mut device = SoftwareGpuDevice::default();
        let desc = PipelineDesc::new("main", "vs_main", "fs_main").unwrap();
        let first = device.create_pipeline(&desc).unwrap();
        assert_eq!(first.id, 1);
        assert_eq!(first.backend, GpuBackend::Software);
        assert_eq!(device.create_pipeline(&desc).unwrap().id, 2);
        assert!(PipelineDesc::new("", "vs", "fs").is_err());
    }

    /// Test-only reproduction of the pre-a8de5e5 readback path: one per-call
    /// COPY_DST | COPY_SRC buffer, texture->buffer copy + submit, then
    /// `DownloadBuffer::read_buffer` (a second MAP_READ buffer + buffer copy),
    /// then the same bounded poll loop. Lives in the test module so it can reach
    /// the private `device`/`queue` fields without widening the public API.
    #[cfg(feature = "gpu")]
    fn read_texture_rgba_legacy(
        gpu: &WgpuDevice,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let device = &gpu.device;
        let queue = &gpu.queue;
        let bytes_per_row = ((width * 4 + 255) / 256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_readback_legacy"),
            size: (bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture, mip_level: 0, origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        #[allow(deprecated)]
        wgpu::util::DownloadBuffer::read_buffer(
            device, queue, &buffer.slice(..),
            move |result| { let _ = sender.send(result); },
        );
        let raw = loop {
            device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                break result.map_err(|_| KeystoneError::invalid("GPU readback failed"))?;
            }
        };
        let mut rgb = vec![0u8; (width * height * 3) as usize];
        let row_stride = bytes_per_row as usize;
        let out_stride = width as usize * 3;
        for (row, out) in raw.chunks_exact(row_stride).zip(rgb.chunks_exact_mut(out_stride)) {
            for (source, target) in row.chunks_exact(4).zip(out.chunks_exact_mut(3)) {
                target[0] = source[0];
                target[1] = source[1];
                target[2] = source[2];
            }
        }
        Ok(rgb)
    }

    const MAX_REGRESSION_FACTOR: f64 = 1.10;
    const READBACK_1080P_BUDGET_MS: f64 = 5.0;

    /// Pure verdict for the readback speed targets. Kept separate from the
    /// printed line so a run can never report `pass=true` when the targets did
    /// not hold (or when the release-only asserts were disabled in debug).
    fn readback_targets_pass(single_median: f64, legacy_median: f64, single_p90: f64) -> bool {
        single_median <= legacy_median * MAX_REGRESSION_FACTOR
            && single_p90 < READBACK_1080P_BUDGET_MS
    }

    #[test]
    fn readback_targets_verdict_is_failing_and_bounded() {
        assert!(readback_targets_pass(2.850, 2.964, 3.106));
        assert!(!readback_targets_pass(2.850, 2.964, 69.990), "p90 over budget");
        assert!(!readback_targets_pass(4.0, 2.964, 3.106), "regression over 10%");
    }

    /// Controlled, single-process A/B of the two readback implementations.
    /// Both read the SAME static 1920x1080 texture, so host noise and render
    /// cost are removed; only the copy/map/poll path is measured. Alternating
    /// order cancels drift, and each path is timed separately. The speed
    /// asserts are release-only; the printed verdict says `unchecked` in debug.
    #[cfg(feature = "gpu")]
    #[test]
    fn ab_readback_legacy_vs_single() {
        let Some(gpu) = WgpuDevice::new() else {
            println!("no GPU adapter available; skipping A/B readback benchmark");
            return;
        };
        let (width, height) = (1920u32, 1080u32);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ab_readback_texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Define the contents once (outside timing) so both paths copy real data.
        let rgba = vec![64u8; (width * height * 4) as usize];
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height),
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );

        // Warm up both paths so shader/buffer/pipeline warm-up is excluded.
        for _ in 0..3 {
            read_texture_rgba_legacy(&gpu, &texture, width, height).unwrap();
            gpu.read_texture_rgba(&texture, width, height).unwrap();
        }

        // 30 alternating samples per path; median and p90 resist host-noise
        // outliers that made shorter runs report conflicting winners.
        let iterations = 30usize;
        let mut legacy_samples = Vec::with_capacity(iterations);
        let mut single_samples = Vec::with_capacity(iterations);
        for i in 0..iterations {
            let mut run = |single: bool| {
                let started = std::time::Instant::now();
                if single {
                    gpu.read_texture_rgba(&texture, width, height).unwrap();
                } else {
                    read_texture_rgba_legacy(&gpu, &texture, width, height).unwrap();
                }
                started.elapsed().as_secs_f64() * 1000.0
            };
            if i % 2 == 0 {
                legacy_samples.push(run(false));
                single_samples.push(run(true));
            } else {
                single_samples.push(run(true));
                legacy_samples.push(run(false));
            }
        }
        fn percentile(samples: &mut Vec<f64>, fraction: f64) -> f64 {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
            samples[(samples.len() as f64 * fraction) as usize]
        }
        let legacy_median = percentile(&mut legacy_samples, 0.5);
        let single_median = percentile(&mut single_samples, 0.5);
        let legacy_p90 = percentile(&mut legacy_samples, 0.9);
        let single_p90 = percentile(&mut single_samples, 0.9);
        let winner = if legacy_median < single_median { "legacy" } else { "single" };
        println!(
            "READBACK_AB: samples={} legacy_median_ms={:.3} single_median_ms={:.3} \
             legacy_p90_ms={:.3} single_p90_ms={:.3} winner={}",
            iterations, legacy_median, single_median, legacy_p90, single_p90, winner
        );
        // Explicit Speed targets for the remaining readback cost:
        //  * the new path must not regress by more than 10% against legacy;
        //  * a 1080p readback must stay under 5 ms. External justification: a
        //    60 FPS frame is 16.67 ms, so one offscreen readback may consume at
        //    most ~30% of a frame and still leave the rest for simulation and
        //    rasterisation.
        let verdict = readback_targets_pass(single_median, legacy_median, single_p90);
        if !cfg!(debug_assertions) {
            assert!(
                single_median <= legacy_median * MAX_REGRESSION_FACTOR,
                "single-buffer readback regressed: {single_median:.3} ms vs {legacy_median:.3} ms"
            );
            assert!(
                single_p90 < READBACK_1080P_BUDGET_MS,
                "1080p readback p90 exceeded the {READBACK_1080P_BUDGET_MS} ms budget: {single_p90:.3} ms"
            );
        }
        let status = if cfg!(debug_assertions) {
            "unchecked"
        } else if verdict {
            "true"
        } else {
            "false"
        };
        println!(
            "READBACK_TARGETS: release_only=true max_regression_factor={MAX_REGRESSION_FACTOR} budget_ms={READBACK_1080P_BUDGET_MS} pass={status}"
        );
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn render_with_post_applies_fxaa_to_a_real_frame() {
        let Some(gpu) = WgpuDevice::new() else {
            println!("no GPU adapter; skipping FXAA integration check");
            return;
        };
        let (width, height) = (64u32, 64u32);
        let post = crate::gpu_passes::PostPass::new(true, "none", 1.0, 0.0, "fxaa").unwrap();
        let raw = gpu.render_triangle(width, height).unwrap();
        let rendered = gpu.render_with_post(&post, width, height,
            || Ok(raw.clone())).unwrap();
        assert_eq!(rendered.len(), (width * height * 3) as usize);
        let expected = crate::fxaa::filter_rgb(
            &raw, width as usize, height as usize, crate::fxaa::DEFAULT_EDGE_THRESHOLD).unwrap();
        assert_eq!(rendered, expected, "shell must delegate to the pure FXAA core");
    }
}
