//! Deterministic render-pass graph for the headless framebuffer.
//!
//! Passes run in declaration order; enable/disable flags change the pixels but
//! never the simulation state. The graph is a CPU pipeline (the approved final
//! backend) — no GPU device is involved.

use crate::render::{apply_bloom, apply_post, Framebuffer};
use crate::scene::PostSettings;
use serde_json::{json, Value};

/// A stage in the frame pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    Scene,
    Shadow,
    Bloom,
    Post,
    Overlay,
}

impl PassKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Scene => "scene", Self::Shadow => "shadow", Self::Bloom => "bloom",
            Self::Post => "post", Self::Overlay => "overlay",
        }
    }
}

/// One configured pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramePass {
    pub name: &'static str,
    pub kind: PassKind,
    pub enabled: bool,
}

/// An ordered list of passes. Scene rendering happens before the graph runs.
#[derive(Debug, Clone)]
pub struct FrameGraph {
    passes: Vec<FramePass>,
}

impl Default for FrameGraph {
    fn default() -> Self {
        Self {
            passes: vec![
                FramePass { name: "scene", kind: PassKind::Scene, enabled: true },
                FramePass { name: "shadow", kind: PassKind::Shadow, enabled: true },
                FramePass { name: "bloom", kind: PassKind::Bloom, enabled: true },
                FramePass { name: "post", kind: PassKind::Post, enabled: true },
                FramePass { name: "overlay", kind: PassKind::Overlay, enabled: true },
            ],
        }
    }
}

impl FrameGraph {
    pub fn new() -> Self { Self::default() }

    pub fn passes(&self) -> &[FramePass] { &self.passes }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) -> bool {
        if let Some(pass) = self.passes.iter_mut().find(|pass| pass.name == name) {
            pass.enabled = enabled;
            true
        } else { false }
    }

    pub fn is_enabled(&self, name: &str) -> bool {
        self.passes.iter().find(|pass| pass.name == name).map(|pass| pass.enabled).unwrap_or(false)
    }

    /// Validate the graph: pass names must be unique and `scene` must come first.
    pub fn validate(&self) -> Result<(), String> {
        let mut names = std::collections::HashSet::new();
        for pass in &self.passes {
            if !names.insert(pass.name) { return Err(format!("duplicate frame pass: {}", pass.name)); }
        }
        if self.passes.first().map(|pass| pass.kind) != Some(PassKind::Scene) {
            return Err("the scene pass must come first".to_string());
        }
        Ok(())
    }

    /// Run enabled passes over the framebuffer in declaration order.
    pub fn execute(&self, frame: &mut Framebuffer, post: &PostSettings) {
        if self.validate().is_err() { return; }
        for pass in &self.passes {
            if !pass.enabled { continue; }
            match pass.kind {
                // The shadow map needs scene nodes and a camera, so it is
                // applied by the engine before the graph runs.
                PassKind::Scene | PassKind::Shadow | PassKind::Overlay => {}
                PassKind::Bloom => apply_bloom(frame, 0.3, 0.35),
                PassKind::Post => apply_post(frame, post),
            }
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "valid": self.validate().is_ok(),
            "passes": self.passes.iter().map(|pass| json!({
                "name": pass.name, "kind": pass.kind.as_str(), "enabled": pass.enabled,
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Framebuffer;

    #[test]
    fn graph_reports_default_order_and_validation() {
        let graph = FrameGraph::new();
        assert!(graph.validate().is_ok());
        assert_eq!(graph.passes().len(), 5);
        assert_eq!(graph.report()["passes"][0]["kind"], "scene");
        let mut broken = graph.clone();
        broken.passes[0].name = "post";
        assert!(broken.validate().is_err());
    }

    #[test]
    fn enable_disable_changes_pixels() {
        let mut frame = Framebuffer::new(8, 8);
        frame.clear([10, 10, 10]);
        frame.set_pixel(4, 4, [255, 255, 255]);

        let mut graph = FrameGraph::new();
        let post = PostSettings::default();
        let mut enabled = frame.clone();
        graph.execute(&mut enabled, &post);
        assert!(graph.set_enabled("bloom", false));
        assert!(!graph.is_enabled("bloom"));
        let mut disabled = frame.clone();
        graph.execute(&mut disabled, &post);
        assert_ne!(enabled.as_rgb(), disabled.as_rgb(), "bloom must affect pixels");
    }

    #[test]
    fn post_order_is_deterministic() {
        let mut frame = Framebuffer::new(4, 4);
        frame.clear([64, 128, 192]);
        let post = PostSettings::default();
        let mut first = frame.clone();
        FrameGraph::new().execute(&mut first, &post);
        let mut second = frame.clone();
        FrameGraph::new().execute(&mut second, &post);
        assert_eq!(first.as_rgb(), second.as_rgb());
    }
}
