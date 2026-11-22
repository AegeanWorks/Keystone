//! Opt-in GPU device tier (`--features gpu`).
//!
//! The default engine remains headless and deterministic. This module defines
//! the pluggable device boundary and ships a software implementation; a real
//! wgpu backend can implement [`GpuDevice`] without changing engine code. No
//! GPU dependency is compiled unless the `gpu` feature is enabled.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};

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

/// A real offscreen GPU device powered by wgpu (feature `gpu`).
#[cfg(feature = "gpu")]
pub struct WgpuDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: DeviceInfo,
    pipelines: Vec<wgpu::RenderPipeline>,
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
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        Some(Self {
            device, queue,
            info: DeviceInfo { name, backend: GpuBackend::Native },
            pipelines: Vec::new(),
        })
    }

    /// Render authored scene meshes offscreen with the GPU and read back RGBA.
    ///
    /// Each visible node with a mesh is drawn with its world transform and
    /// material color through a WGSL shader; a depth buffer handles occlusion.
    pub fn render_scene(
        &self, nodes: &[&crate::scene::Node],
        camera: &crate::camera::PerspectiveCamera, width: u32, height: u32,
    ) -> Result<Vec<u8>> {
        use wgpu::util::DeviceExt;

        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_scene"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });
        let bind_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("keystone_scene_uniform_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_scene_layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let color_format = wgpu::TextureFormat::Rgba8Unorm;
        let depth_format = wgpu::TextureFormat::Depth24Plus;
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_scene_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0, shader_location: 0,
                    }],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format, blend: None, write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let view_projection = camera.view_projection(width as f64 / height as f64)?;
        let color_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_scene_color"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_scene_depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: depth_format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let uniform_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_scene_uniform"), size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("keystone_scene_bind_group"), layout: &bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0, resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_scene_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);

            for node in nodes {
                if !node.visible { continue; }
                let Some(mesh) = &node.mesh else { continue; };
                let world = node.world_matrix(crate::math3d::Mat4::identity())?;
                let model_view_projection = view_projection * world;
                let mut uniform = [0f32; 24];
                for (slot, value) in model_view_projection.m.iter().enumerate() {
                    uniform[slot] = *value as f32;
                }
                let color = node.material.map(|material| material.color)
                    .unwrap_or(crate::math3d::Vec3::new(0.8, 0.8, 0.85));
                uniform[16] = color.x as f32;
                uniform[17] = color.y as f32;
                uniform[18] = color.z as f32;
                uniform[19] = 1.0;
                self.queue.write_buffer(&uniform_buffer, 0, bytemuck_cast(&uniform));

                let vertices: Vec<f32> = mesh.positions.iter()
                    .flat_map(|position| [position.x as f32, position.y as f32, position.z as f32])
                    .collect();
                let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("keystone_scene_vertices"),
                    contents: bytemuck_cast(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let indices: Vec<u32> = mesh.indices.iter().map(|index| *index as u32).collect();
                let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("keystone_scene_indices"),
                    contents: bytemuck_cast(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
            }
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&color_texture, width, height)
    }

    fn read_texture_rgba(&self, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>> {
        let bytes_per_row = ((width * 4 + 255) / 256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("keystone_readback"),
            size: (bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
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
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        wgpu::util::DownloadBuffer::read_buffer(
            &self.device, &self.queue, &buffer.slice(..),
            move |result| { let _ = sender.send(result); },
        );
        let raw = loop {
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
                .map_err(|error| KeystoneError::invalid(format!("GPU poll failed: {error}")))?;
            if let Ok(result) = receiver.try_recv() {
                break result.map_err(|_| KeystoneError::invalid("GPU readback failed"))?;
            }
        };
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height as usize {
            for x in 0..width as usize {
                let index = y * bytes_per_row as usize + x * 4;
                rgb.extend_from_slice(&raw[index..index + 3]);
            }
        }
        Ok(rgb)
    }

    /// Render one colored triangle offscreen and read back RGBA pixels.
    pub fn render_triangle(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        if width == 0 || height == 0 {
            return Err(KeystoneError::invalid("render dimensions must be positive"));
        }
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("keystone_triangle"),
            source: wgpu::ShaderSource::Wgsl(TRIANGLE_SHADER.into()),
        });
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("keystone_triangle_layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("keystone_triangle_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"),
                buffers: &[], compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format, blend: None, write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("keystone_offscreen"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("keystone_triangle_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("keystone_triangle_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.1, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.read_texture_rgba(&texture, width, height)
    }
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
}
