//! GPU-side resource layer and renderer statistics (Rust headless analogue of
//! `keystone/gpu/*`). No OpenGL context is required: draws go through the
//! deterministic software rasterizer in `render.rs`.

use crate::batch::plan_batches;
use crate::camera::PerspectiveCamera;
use crate::culling::{aabb_visible, extract_planes, world_bounds};
use crate::error::{KeystoneError, Result};
use crate::geometry::MeshData;
use crate::input::InputSource;
use crate::render::{render_mesh, Framebuffer};
use crate::scene::{Camera, Scene};
use crate::texture::TextureData;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const KEY_NAMES: &[&str] = &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "w", "a", "s", "d", "q", "e", "r", "f", "j", "space",
    "left_shift", "up", "down", "left", "right", "h", "p", "enter",
    "escape", "f1",
];

/// Refuse a context that cannot run the 3.3 core shader pipeline.
pub fn require_opengl_33(version: &str) -> Result<()> {
    let digits: Vec<u32> = version.chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>().split('.')
        .filter_map(|part| part.parse::<u32>().ok()).collect();
    let major = digits.first().copied().unwrap_or(0);
    let minor = digits.get(1).copied().unwrap_or(0);
    if (major, minor) < (3, 3) {
        return Err(KeystoneError::invalid(format!(
            "OpenGL 3.3 is required, but the driver reports '{}'.",
            if version.is_empty() { "unknown" } else { version }
        )));
    }
    Ok(())
}

/// Headless stand-in for `GLContext`: owns window state and input sampling.
#[derive(Debug, Clone)]
pub struct RenderContext {
    pub width: usize,
    pub height: usize,
    pub title: String,
    keys: BTreeSet<String>,
    mouse: bool,
    cursor: (f64, f64),
    captured: bool,
    close_requested: bool,
}

impl RenderContext {
    pub fn new(width: usize, height: usize, title: &str) -> Result<Self> {
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("window width and height must be positive")); }
        Ok(Self {
            width, height, title: title.to_string(), keys: BTreeSet::new(),
            mouse: false, cursor: (0.0, 0.0), captured: false, close_requested: false,
        })
    }

    pub fn with_defaults() -> Self { Self::new(960, 540, "Keystone").unwrap() }

    pub fn version(&self) -> &'static str { "OpenGL 3.3 Core (headless)" }
    pub fn should_close(&self) -> bool { self.close_requested }
    pub fn request_close(&mut self) { self.close_requested = true; }
    pub fn set_key(&mut self, key: &str, down: bool) {
        if down { self.keys.insert(key.to_string()); } else { self.keys.remove(key); }
    }
    pub fn set_mouse(&mut self, down: bool) { self.mouse = down; }
    pub fn set_cursor(&mut self, x: f64, y: f64) { self.cursor = (x, y); }
    pub fn set_cursor_captured(&mut self, captured: bool) { self.captured = captured; }
    pub fn captured(&self) -> bool { self.captured }
    pub fn set_title(&mut self, title: &str) { self.title = title.to_string(); }
}

impl InputSource for RenderContext {
    fn key_down(&self, key: &str) -> bool { self.keys.contains(key) }
    fn mouse_down(&self, button: &str) -> bool { button == "left" && self.mouse }
    fn cursor_position(&self) -> (f64, f64) { self.cursor }
}

/// One immutable mesh upload with its interleaved vertex stream.
#[derive(Debug, Clone)]
pub struct GpuMesh {
    pub mesh: MeshData,
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
}

impl GpuMesh {
    pub fn new(mesh: MeshData) -> Self {
        let vertices = mesh.interleaved().into_iter().map(|value| value as f32).collect();
        let indices = mesh.indices.iter().map(|index| *index as u32).collect();
        Self { mesh, vertices, indices }
    }

    pub fn vertex_count(&self) -> usize { self.mesh.vertex_count() }
    pub fn triangle_count(&self) -> usize { self.mesh.triangle_count() }
    pub fn stride() -> usize { 11 * 4 }
}

/// An uploaded texture payload.
#[derive(Debug, Clone)]
pub struct GpuTexture {
    pub texture: TextureData,
}

impl GpuTexture {
    pub fn new(texture: TextureData) -> Self { Self { texture } }
    pub fn dimensions(&self) -> (usize, usize) { (self.texture.width, self.texture.height) }
}

/// A shader program with named uniform slots.
#[derive(Debug, Clone)]
pub struct ShaderProgram {
    pub name: String,
    pub vertex_source: String,
    pub fragment_source: String,
    uniforms: BTreeMap<String, f64>,
}

impl ShaderProgram {
    pub fn new(name: &str, vertex_source: &str, fragment_source: &str) -> Self {
        Self {
            name: name.to_string(), vertex_source: vertex_source.to_string(),
            fragment_source: fragment_source.to_string(), uniforms: BTreeMap::new(),
        }
    }

    pub fn set_uniform(&mut self, name: &str, value: f64) { self.uniforms.insert(name.to_string(), value); }
    pub fn uniform(&self, name: &str) -> Option<f64> { self.uniforms.get(name).copied() }
}

/// Per-instance model/normal matrices for instanced draws.
#[derive(Debug, Default)]
pub struct InstanceBuffer {
    models: Vec<[f64; 16]>,
    normals: Vec<[f64; 9]>,
}

impl InstanceBuffer {
    pub fn new() -> Self { Self::default() }

    pub fn push(&mut self, model: [f64; 16], normal: [f64; 9]) -> Result<()> {
        self.models.push(model);
        self.normals.push(normal);
        Ok(())
    }

    pub fn len(&self) -> usize { self.models.len() }
    pub fn is_empty(&self) -> bool { self.models.is_empty() }
}

/// CPU-side renderer producing framebuffers and deterministic draw statistics.
pub struct Renderer {
    pub width: usize,
    pub height: usize,
    pub last_stats: Value,
}

impl Renderer {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("render width and height must be positive")); }
        Ok(Self { width, height, last_stats: json!({"draw_calls": 0, "triangles": 0}) })
    }

    /// Render a scene with a perspective camera into a framebuffer.
    pub fn render(&mut self, scene: &Scene, camera: &Camera) -> Result<Framebuffer> {
        let view_projection = camera.projection()? * camera.view()?;
        let planes = extract_planes(view_projection)?;
        let mut frame = Framebuffer::new(self.width, self.height);
        let bg = scene.background;
        frame.clear([
            (bg.x.clamp(0.0, 1.0) * 255.0).round() as u8,
            (bg.y.clamp(0.0, 1.0) * 255.0).round() as u8,
            (bg.z.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]);
        let mut draws = 0usize;
        let mut triangles = 0usize;
        let mut culled = 0usize;
        let mut nodes = Vec::new();
        scene.root.traverse(&mut nodes);
        for node in nodes {
            if !node.visible { continue; }
            let Some(mesh) = &node.mesh else { continue; };
            draws += 1;
            triangles += mesh.triangle_count();
            let model = node.transform.matrix()?;
            if let Ok((low, high)) = world_bounds(mesh, model) {
                if !aabb_visible(low, high, &planes) { culled += 1; continue; }
            }
            render_mesh(
                &mut frame, mesh, &node.transform, camera,
                node.material.map(|m| {
                    let c = m.color;
                    [(c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8]
                }).unwrap_or([200, 200, 200]),
            )?;
        }
        let plan = plan_batches(scene)?;
        self.last_stats = json!({
            "draw_calls": draws,
            "triangles": triangles,
            "instanced_calls": plan["instanced_calls"],
            "instances": draws,
            "shadow_calls": 0,
            "sprite_calls": 0,
            "sprites": 0,
            "overlay_calls": plan["overlay_calls"],
            "overlay_triangles": plan["overlay_triangles"],
            "overlay_nodes": 0,
            "culled_nodes": culled,
        });
        Ok(frame)
    }

    /// Render using an engine-style yaw/pitch camera.
    pub fn render_perspective(&mut self, scene: &Scene, camera: &PerspectiveCamera) -> Result<Framebuffer> {
        let view = camera.view_matrix()?;
        let base = Camera::default();
        let mut adapted = base;
        adapted.position = camera.position;
        adapted.target = camera.position + camera.forward();
        adapted.up = camera.up();
        adapted.fov_y_degrees = camera.fov_y;
        adapted.near = camera.near;
        adapted.far = camera.far;
        let _ = view;
        self.render(scene, &adapted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;
    use crate::scene::Node;

    #[test]
    fn context_and_key_names() {
        assert_eq!(KEY_NAMES.len(), 30);
        assert!(require_opengl_33(" OpenGL 4.6 Core ").is_ok());
        assert!(require_opengl_33("2.1").is_err());
        let mut ctx = RenderContext::new(800, 600, "demo").unwrap();
        ctx.set_key("w", true);
        assert!(ctx.key_down("w"));
        ctx.set_key("w", false);
        assert!(!ctx.key_down("w"));
        ctx.set_cursor(3.0, 4.0);
        assert_eq!(ctx.cursor_position(), (3.0, 4.0));
        ctx.request_close();
        assert!(ctx.should_close());
    }

    #[test]
    fn gpu_resources_and_renderer_stats() {
        let mesh = GpuMesh::new(primitives::cube_default());
        assert_eq!(mesh.triangle_count(), 12);
        assert_eq!(mesh.vertices.len(), 24 * 11);
        assert_eq!(GpuMesh::stride(), 44);
        let tex = GpuTexture::new(TextureData::checker(4, [0.1; 3], [0.2; 3], 1, "t").unwrap());
        assert_eq!(tex.dimensions(), (4, 4));
        let mut shader = ShaderProgram::new("pbr", "vs", "fs");
        shader.set_uniform("exposure", 1.12);
        assert_eq!(shader.uniform("exposure"), Some(1.12));
        let mut instances = InstanceBuffer::new();
        instances.push([0.0; 16], [0.0; 9]).unwrap();
        assert_eq!(instances.len(), 1);

        let mut scene = Scene::new("demo");
        let mut node = Node::new("cube").with_id("cube").unwrap();
        node.mesh = Some(primitives::cube_default());
        scene.add(node).unwrap();
        let mut renderer = Renderer::new(32, 32).unwrap();
        let frame = renderer.render(&scene, &Camera::default()).unwrap();
        assert_eq!(frame.as_rgb().len(), 32 * 32 * 3);
        assert_eq!(renderer.last_stats["draw_calls"], 1);
        assert_eq!(renderer.last_stats["triangles"], 12);
    }
}
