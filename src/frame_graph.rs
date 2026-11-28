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
    Cascade,
    Ssao,
    GBuffer,
    DeferredLighting,
    Oit,
    Bloom,
    Post,
    Overlay,
}

impl PassKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Scene => "scene", Self::Shadow => "shadow",
            Self::Cascade => "cascade", Self::Ssao => "ssao",
            Self::GBuffer => "gbuffer", Self::DeferredLighting => "deferred",
            Self::Oit => "oit",
            Self::Bloom => "bloom", Self::Post => "post", Self::Overlay => "overlay",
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
                FramePass { name: "cascade", kind: PassKind::Cascade, enabled: false },
                FramePass { name: "ssao", kind: PassKind::Ssao, enabled: false },
                FramePass { name: "gbuffer", kind: PassKind::GBuffer, enabled: false },
                FramePass { name: "deferred", kind: PassKind::DeferredLighting, enabled: false },
                FramePass { name: "oit", kind: PassKind::Oit, enabled: false },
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

    /// Run enabled passes with the default deferred settings.
    pub fn execute(&self, frame: &mut Framebuffer, post: &PostSettings) {
        self.execute_with_deferred(frame, post, &crate::deferred_render::DeferredSettings::default());
    }

    /// Run enabled passes with explicit cascade/SSAO settings. Cascade maps
    /// are computed by the renderer before the graph runs, like the shadow map.
    pub fn execute_with_deferred(
        &self, frame: &mut Framebuffer, post: &PostSettings,
        deferred: &crate::deferred_render::DeferredSettings,
    ) {
        if self.validate().is_err() { return; }
        for pass in &self.passes {
            if !pass.enabled { continue; }
            match pass.kind {
                PassKind::Scene | PassKind::Shadow | PassKind::Cascade
                | PassKind::GBuffer | PassKind::DeferredLighting | PassKind::Oit
                | PassKind::Overlay => {}
                PassKind::Ssao => { let _ = crate::deferred_render::apply_ssao(frame, &deferred.ssao); }
                PassKind::Bloom => apply_bloom(frame, 0.3, 0.35),
                PassKind::Post => apply_post(frame, post),
            }
        }
    }

    /// Run the graph with a prepared G-buffer. The `gbuffer` stage is a
    /// descriptor: the renderer fills it before this call; `deferred` shades
    /// it into the framebuffer when enabled.
    pub fn execute_gbuffer(
        &self, frame: &mut Framebuffer,
        gbuffer: Option<&crate::gbuffer::GBuffer>,
        lights: &[crate::scene::DirectionalLight], ambient: crate::math3d::Vec3,
        post: &PostSettings,
    ) {
        if self.validate().is_err() { return; }
        for pass in &self.passes {
            if !pass.enabled { continue; }
            match pass.kind {
                PassKind::DeferredLighting => {
                    if let Some(buffer) = gbuffer {
                        if let Ok(lit) = crate::gbuffer::deferred_lighting(buffer, lights, ambient) {
                            frame.color_mut().copy_from_slice(lit.as_rgb());
                            for y in 0..frame.height {
                                for x in 0..frame.width {
                                    if let Some(depth) = lit.depth_at(x, y) { frame.set_depth(x, y, depth); }
                                }
                            }
                        }
                    }
                }
                PassKind::Scene | PassKind::Shadow | PassKind::Cascade
                | PassKind::GBuffer | PassKind::Oit | PassKind::Overlay => {}
                PassKind::Ssao => {
                    let settings = crate::deferred_render::DeferredSettings::default();
                    let _ = crate::deferred_render::apply_ssao(frame, &settings.ssao);
                }
                PassKind::Bloom => apply_bloom(frame, 0.3, 0.35),
                PassKind::Post => apply_post(frame, post),
            }
        }
    }

    /// Run the graph with transparent fragments for the OIT stage.
    pub fn execute_with_oit(
        &self, frame: &mut Framebuffer,
        fragments: &[crate::transparent_oit::OitFragment],
        config: &crate::transparent_oit::OitConfig, post: &PostSettings,
    ) {
        if self.validate().is_err() { return; }
        for pass in &self.passes {
            if !pass.enabled { continue; }
            match pass.kind {
                PassKind::Oit => {
                    let _ = crate::gbuffer::composite_transparent_oit(frame, fragments, config);
                }
                PassKind::Scene | PassKind::Shadow | PassKind::Cascade
                | PassKind::GBuffer | PassKind::DeferredLighting | PassKind::Overlay => {}
                PassKind::Ssao => {
                    let settings = crate::deferred_render::DeferredSettings::default();
                    let _ = crate::deferred_render::apply_ssao(frame, &settings.ssao);
                }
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
        assert_eq!(graph.passes().len(), 10);
        assert_eq!(graph.report()["passes"][0]["kind"], "scene");
        assert_eq!(graph.report()["passes"][2]["name"], "cascade");
        assert_eq!(graph.report()["passes"][3]["name"], "ssao");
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
