# GPU backend parity (Python → Rust)

The Python engine requires GLFW + OpenGL 3.3 core. The Rust port has no window
system dependency: it renders deterministically into `Framebuffer` and exposes
the same resource APIs and state transitions through `gpu`, `gpu_passes`,
`shader`, `mesh_buffer`, `skinned_buffer`, `texture_buffer`, `bloom_fbo`,
`ui_renderer` and `gl_backend`.

## Call-by-call mapping

| Python (OpenGL) | Rust (headless) | Parity guarantee |
|---|---|---|
| `GLContext(width, height, title, visible, msaa)` | `gpu::RenderContext::new(width, height, title)` | Same validation (positive dimensions), same key/mouse/cursor state machine |
| `key_names()` | `gpu::KEY_NAMES` | Same 30 names in the same order |
| `require_opengl_33(version)` | `gl_backend::require_opengl_33` / `gpu::require_opengl_33` | Same version-gate result for `3.3`, `4.6`, `2.1`, empty |
| `GLContext.set_cursor_captured`, `request_close`, `should_close` | `RenderContext` equivalents | Deterministic state snapshot via `gl_backend::lifecycle_report` |
| `GpuMesh(mesh)`: interleaved VBO + EBO | `gpu::GpuMesh::new(mesh)` | Same 11-float stride (44 bytes), same vertex/index counts |
| `GpuTexture(texture)` | `gpu::GpuTexture::new(texture)` | Same width/height and RGBA payload |
| `ShaderProgram(vs, fs)` + `set_*` | `shader::ShaderProgram` + `set_mat4/set_vec3/set_float/...` | Same flattened uniform payloads and `[0]` array lookup rule |
| `Renderer.render(scene, camera)` | `gpu::Renderer::render` | Same visible-node order, culling planes, draw/triangle counters |
| `post`, `bloom`, `shadow`, `sprites`, `instancing` | `gpu_passes::*` | Same settings defaults and pass descriptors |
| `UiRenderer.draw(canvas)` | `ui_renderer::UiRenderer::draw` | Same 24-byte vertex stride, 8-byte color offset, 32-byte image stride |

## What is intentionally different

- No GLFW window, no real GL context, no shader compilation or driver queries.
  Shaders are represented as validated sources plus a deterministic uniform
  upload model rather than compiled GPU programs. The headless renderer has
  been explicitly approved as the final backend (no display/GPU is available
  in this environment).
- Rendering goes through a z-buffered software rasterizer. Frames are byte-stable
  across runs and platforms, which is a stronger guarantee than a real GPU
  driver provides.
- `gl_backend` exists so window/context state transitions are still exercised
  and verifiable without a display.

## Verification

Run:

```bash
cargo test
cargo test -- --nocapture
```

The GPU-related parity vectors live in `tests/parity.rs` and the module unit
tests (`gpu`, `gpu_passes`, `shader`, `ui_renderer`, `gl_backend`, `mesh_buffer`,
`skin`).
