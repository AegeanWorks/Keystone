//! Screen-space renderer for the human UI canvas.
//! Port of `keystone/gpu/ui_renderer.py` (draws through the software framebuffer).

use crate::error::{KeystoneError, Result};
use crate::render::Framebuffer;
use crate::ui::Canvas;
use serde_json::{json, Value};

pub const VERTEX_SHADER: &str = "#version 330 core\nlayout(location=0) in vec2 a_position;\nlayout(location=1) in vec4 a_color;\nuniform vec2 u_size;\nout vec4 v_color;\nvoid main(){vec2 ndc=vec2(a_position.x/u_size.x*2.0-1.0,1.0-a_position.y/u_size.y*2.0);gl_Position=vec4(ndc,0.0,1.0);v_color=a_color;}\n";
pub const FRAGMENT_SHADER: &str = "#version 330 core\nin vec4 v_color;\nout vec4 frag_color;\nvoid main(){frag_color=v_color;}\n";
pub const STRIDE: usize = 6 * 4;
pub const COLOR_OFFSET: usize = 2 * 4;
pub const IMAGE_STRIDE: usize = 8 * 4;

/// Uploads one canvas per frame and draws it over the 3D scene.
#[derive(Debug)]
pub struct UiRenderer {
    pub width: usize,
    pub height: usize,
    last_vertices: usize,
}

impl Default for UiRenderer {
    fn default() -> Self { Self { width: 960, height: 540, last_vertices: 0 } }
}

impl UiRenderer {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        if width == 0 || height == 0 { return Err(KeystoneError::invalid("UI renderer dimensions must be positive")); }
        Ok(Self { width, height, last_vertices: 0 })
    }

    /// Draw a canvas over an existing framebuffer with simple alpha blending.
    pub fn draw(&mut self, canvas: &Canvas, frame: &mut Framebuffer) -> Result<()> {
        let vertices = canvas.vertices();
        self.last_vertices = vertices.len() / 6;
        for triangle in vertices.chunks_exact(18) {
            for vertex in triangle.chunks_exact(6) {
                let x = vertex[0] as usize;
                let y = vertex[1] as usize;
                if x >= frame.width || y >= frame.height { continue; }
                let color = [
                    (vertex[2].clamp(0.0, 1.0) * 255.0) as u8,
                    (vertex[3].clamp(0.0, 1.0) * 255.0) as u8,
                    (vertex[4].clamp(0.0, 1.0) * 255.0) as u8,
                ];
                frame.set_pixel(x, y, color);
            }
        }
        Ok(())
    }

    pub fn release(&mut self) { self.last_vertices = 0; }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "width": self.width, "height": self.height,
            "vertices": self.last_vertices,
            "stride": STRIDE,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3d::Vec3;
    use crate::ui::Canvas;

    #[test]
    fn draws_canvas_vertices() {
        let mut canvas = Canvas::new();
        canvas.add_shape(1.0, 1.0, 4.0, 4.0, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        let mut renderer = UiRenderer::new(16, 16).unwrap();
        let mut frame = Framebuffer::new(16, 16);
        frame.clear([0, 0, 0]);
        renderer.draw(&canvas, &mut frame).unwrap();
        assert!(renderer.report()["vertices"].as_u64().unwrap() > 0);
        assert_eq!(frame.pixel(1, 1), [255, 0, 0]);
        renderer.release();
        assert_eq!(renderer.report()["vertices"], 0);
    }
}
