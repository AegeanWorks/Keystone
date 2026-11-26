# GPU backend parity (Python → Rust)

The historical Python engine required GLFW + OpenGL 3.3 core. The Rust port
keeps a deterministic window-free `Framebuffer` as its default backend and
exposes the same resource APIs and state transitions through `gpu`,
`gpu_passes`, `shader`, `mesh_buffer`, `skinned_buffer`, `texture_buffer`,
`bloom_fbo`, `ui_renderer` and `gl_backend`.

The optional `gpu` feature adds a real wgpu 30 offscreen backend with WGSL
pipelines, texture sampling, lighting, shadows, PBR, skinning and instancing.
`audio`, `shader` and `window` add cpal output, naga WGSL validation and a winit
window respectively. `--features full` enables all four without changing the
default deterministic build.

## Call-by-call mapping

| Python (OpenGL) | Rust (headless/default) | Parity guarantee |
|---|---|---|
| `GLContext(width, height, title, visible, msaa)` | `gpu::RenderContext::new(width, height, title)` | Same validation (positive dimensions), same key/mouse/cursor state machine |
| `key_names()` | `gpu::KEY_NAMES` | Same 30 names in the same order |
| `require_opengl_33(version)` | `gl_backend::require_opengl_33` / `gpu::require_opengl_33` | Same version-gate result for `3.3`, `4.6`, `2.1`, empty |
| `GLContext.set_cursor_captured`, `request_close`, `should_close` | `RenderContext` equivalents | Deterministic state snapshot via `gl_backend::lifecycle_report` |
| `GpuMesh(mesh)`: interleaved VBO + EBO | `gpu::GpuMesh::new(mesh)` | Same 11-float stride (44 bytes), same vertex/index counts |
| `GpuTexture(texture)` | `gpu::GpuTexture::new(texture)` | Same width/height and RGBA payload |
| `ShaderProgram(vs, fs)` + `set_*` | `shader::ShaderProgram` + `set_mat4/set_vec3/set_float/...` | Same flattened uniform payloads and `[0]` array lookup rule |
| `Renderer.render(scene, camera)` | `gpu::Renderer::render` | Same opaque visible-node order, culling planes and counters; transparent meshes are sorted far-to-near |
| `post`, `bloom`, `shadow`, `sprites`, `instancing` | `gpu_passes::*` | Same settings defaults and pass descriptors |
| `UiRenderer.draw(canvas)` | `ui_renderer::UiRenderer::draw` | Same 24-byte vertex stride, 8-byte color offset, 32-byte image stride |

## Transparency scope

The default software renderer consumes `Material.opacity`: opaque meshes render
first, transparent meshes blend back-to-front with integer alpha, depth tests
against opaque geometry and do not write transparent depth. This path is used
by both `Engine::capture` and `gpu::Renderer`. Sorting is per mesh, not per
triangle, so intersecting transparent meshes remain a limitation.

The optional wgpu `render_scene`, `render_scene_lit`, `render_scene_pbr`,
`render_content_scene` and `render_scene_shadowed` paths forward
`Material.opacity`, draw opaque nodes first and then blend transparent nodes
far-to-near with depth writes disabled. PBR uses the reserved `exposure.w`
uniform slot without changing its 128-float layout. Content preserves its
legacy 8-float opaque batch and adds a separate 9-float transparent batch with
material/texture alpha. Shadowed hard and soft pipelines both gain blended
variants. Transparent sorting remains per mesh rather than per triangle.

## What is intentionally different

- The default build has no GLFW window, real GL context or driver queries.
  Its frames are byte-stable across runs and platforms.
- The optional wgpu tier uses a native adapter and driver, so its pixels and
  timings are hardware-dependent; it is verified separately from the default
  deterministic suite.
- `gl_backend` keeps window/context state transitions exercisable without a
  display, while `window_surface` provides the opt-in native window shell.

## Verification

```bash
cargo test --quiet
cargo test --quiet --features full
cargo build --release
cargo build --release --features full
```

The CPU parity vectors live in `tests/parity.rs` and module unit tests. Pixel
contracts for material opacity live in `tests/material_opacity_parity.rs` and
`tests/transparent_rendering_parity.rs`; hardware render paths and frame budgets
are gated by the `gpu` feature tests. `tests/dogfood.rs` exercises the real CLI
with closed stdin and an ephemeral output directory.
