//! Deterministic wireframe overlay for the headless framebuffer.
//!
//! Lines and AABB edges are projected with the scene camera and drawn after
//! post-processing, so debug geometry never affects lighting or replay state.

use crate::error::Result;
use crate::math3d::Vec3;
use crate::render::Framebuffer;
use serde_json::{json, Value};

/// One 3D line in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugLine {
    pub a: Vec3,
    pub b: Vec3,
    pub color: [u8; 3],
}

/// A collection of wireframe primitives.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DebugDraw {
    pub lines: Vec<DebugLine>,
}

impl DebugDraw {
    pub fn new() -> Self { Self::default() }

    pub fn line(&mut self, a: Vec3, b: Vec3, color: [u8; 3]) {
        self.lines.push(DebugLine { a, b, color });
    }

    /// Add the 12 edges of an axis-aligned box.
    pub fn aabb(&mut self, min: Vec3, max: Vec3, color: [u8; 3]) {
        let corners = [
            Vec3::new(min.x, min.y, min.z), Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, max.y, min.z), Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, min.y, max.z), Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, max.y, max.z), Vec3::new(min.x, max.y, max.z),
        ];
        for (a, b) in [
            (0, 1), (1, 2), (2, 3), (3, 0),
            (4, 5), (5, 6), (6, 7), (7, 4),
            (0, 4), (1, 5), (2, 6), (3, 7),
        ] {
            self.line(corners[a], corners[b], color);
        }
    }

    pub fn clear(&mut self) { self.lines.clear(); }

    pub fn report(&self) -> Value {
        json!({"schema": 1, "lines": self.lines.len()})
    }

    /// Rasterize every primitive over the frame in stable insertion order.
    pub fn draw(&self, frame: &mut Framebuffer, camera: &crate::scene::Camera) -> Result<()> {
        let view_proj = camera.projection()? * camera.view()?;
        for line in &self.lines {
            let a = view_proj.project_point(line.a)?;
            let b = view_proj.project_point(line.b)?;
            let to_screen = |v: Vec3| -> (isize, isize) {
                (
                    ((v.x + 1.0) * 0.5 * frame.width as f64).round() as isize,
                    ((1.0 - v.y) * 0.5 * frame.height as f64).round() as isize,
                )
            };
            let (x0, y0) = to_screen(a);
            let (x1, y1) = to_screen(b);
            draw_line(frame, x0, y0, x1, y1, line.color);
        }
        Ok(())
    }
}

/// Integer Bresenham line in screen space, clipped to the framebuffer.
fn draw_line(frame: &mut Framebuffer, x0: isize, y0: isize, x1: isize, y1: isize, color: [u8; 3]) {
    let mut x = x0;
    let mut y = y0;
    let dx = (x1 - x0).abs();
    let dy = (y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut error = dx - dy;
    loop {
        if x >= 0 && y >= 0 && (x as usize) < frame.width && (y as usize) < frame.height {
            frame.set_pixel(x as usize, y as usize, color);
        }
        if x == x1 && y == y1 { break; }
        let doubled = error * 2;
        if doubled > -dy { error -= dy; x += sx; }
        if doubled < dx { error += dx; y += sy; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Framebuffer;

    #[test]
    fn aabb_adds_twelve_edges() {
        let mut debug = DebugDraw::new();
        debug.aabb(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(debug.lines.len(), 12);
        assert_eq!(debug.report()["lines"], 12);
        debug.clear();
        assert!(debug.lines.is_empty());
    }

    #[test]
    fn wireframe_changes_pixels() {
        let mut debug = DebugDraw::new();
        debug.line(Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), [255, 0, 0]);
        let camera = crate::scene::Camera::default();
        let mut frame = Framebuffer::new(64, 64);
        frame.clear([0, 0, 0]);
        debug.draw(&mut frame, &camera).unwrap();
        assert!(frame.as_rgb().chunks_exact(3).any(|pixel| pixel == [255, 0, 0]),
                "the projected line must paint red pixels");
    }
}
