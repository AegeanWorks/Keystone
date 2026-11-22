//! Deterministic capture routes and evidence diffs (port of `keystone.evidence`).

use crate::camera_path::CameraPath;
use crate::error::{KeystoneError, Result};
use crate::persistence::write_json_atomic;
use crate::replay::stable_hash;
use crate::scene::Scene;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

pub const EVIDENCE_SCHEMA: i32 = 1;
pub const RENDER_FIELDS: &[&str] = &[
    "draw_calls", "triangles", "instanced_calls", "instances", "shadow_calls",
    "sprite_calls", "sprites", "overlay_calls", "overlay_triangles",
    "overlay_nodes", "culled_nodes",
];
pub const STAT_FIELDS: &[&str] = &["mean_luma", "content_ratio", "content_pixels"];

/// One frame to capture, under a label that survives report diffs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub frame: usize,
    pub label: String,
}

impl Checkpoint {
    pub fn new(frame: usize, label: &str) -> Result<Self> {
        if frame == 0 { return Err(KeystoneError::invalid("checkpoint frame must be a positive integer")); }
        if label.trim().is_empty() { return Err(KeystoneError::invalid("checkpoint label must be non-blank")); }
        Ok(Self { frame, label: label.to_string() })
    }
}

/// A deterministic capture plan over one engine session.
pub struct Route {
    pub name: String,
    pub frames: usize,
    pub checkpoints: Vec<Checkpoint>,
    pub stage: Option<Box<dyn FnMut(usize, &mut Scene)>>,
}

impl Route {
    pub fn new(
        name: &str, frames: usize, checkpoints: Vec<Checkpoint>,
        stage: Option<Box<dyn FnMut(usize, &mut Scene)>>,
    ) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("route name must be non-blank")); }
        if frames == 0 { return Err(KeystoneError::invalid("route frames must be a positive integer")); }
        let mut previous = 0;
        let mut labels = std::collections::BTreeSet::new();
        for point in &checkpoints {
            if point.frame <= previous { return Err(KeystoneError::invalid("route checkpoints must be sorted by increasing frame")); }
            if point.frame > frames { return Err(KeystoneError::invalid(format!("checkpoint {:?} is past the route's last frame", point.label))); }
            if !labels.insert(point.label.clone()) { return Err(KeystoneError::invalid(format!("route has duplicate checkpoint label {:?}", point.label))); }
            previous = point.frame;
        }
        Ok(Self { name: name.to_string(), frames, checkpoints, stage })
    }

    pub fn frame_numbers(&self) -> Vec<usize> { self.checkpoints.iter().map(|point| point.frame).collect() }
}

fn slug(label: &str) -> String {
    let cleaned: String = label.to_lowercase().chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let parts: Vec<&str> = cleaned.split('-').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() { "checkpoint".to_string() } else { parts.join("-") }
}

/// Run a route with caller-supplied frame and capture callbacks.
pub fn capture_route<F, C>(
    route: &mut Route, directory: &Path, scene: &mut Scene, mut run: F, mut capture: C,
) -> Result<Value>
where
    F: FnMut(usize, &mut Scene) -> Result<usize>,
    C: FnMut(&Path, &Path) -> Result<Value>,
{
    fs::create_dir_all(directory)?;
    let points: std::collections::BTreeMap<usize, Checkpoint> = route.checkpoints.iter()
        .map(|point| (point.frame, point.clone())).collect();
    let mut samples = Vec::new();
    let mut frames_run = 0usize;
    for frame in 1..=route.frames {
        if let Some(stage) = &mut route.stage { stage(frame, scene); }
        let stepped = run(frame, scene)?;
        frames_run += stepped;
        if stepped == 0 { break; }
        let Some(point) = points.get(&frame) else { continue; };
        let stem = format!("{:04}-{}", frame, slug(&point.label));
        let image = directory.join(format!("{stem}.png"));
        let report_path = directory.join(format!("{stem}.json"));
        let report = capture(&image, &report_path)?;
        let stats = report.get("stats").cloned().unwrap_or(Value::Null);
        let image_block = report.get("image").cloned().unwrap_or(Value::Null);
        samples.push(json!({
            "frame": frame,
            "label": point.label,
            "image": image.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            "report": report_path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            "image_sha256": image_block.get("png_sha256").cloned().unwrap_or(Value::Null),
            "stats": stats,
            "render": Value::Null,
        }));
    }
    let mut summary = json!({
        "schema": EVIDENCE_SCHEMA,
        "route": {
            "name": route.name,
            "frames": route.frames,
            "checkpoints": route.checkpoints.iter()
                .map(|point| json!({"frame": point.frame, "label": point.label}))
                .collect::<Vec<_>>(),
        },
        "frames_run": frames_run,
        "checkpoints": samples,
    });
    let hash_payload = json!({
        "route": route.name,
        "frames_run": frames_run,
        "checkpoints": summary["checkpoints"].as_array().unwrap().iter().map(|sample| json!({
            "label": sample["label"],
            "frame": sample["frame"],
            "image_sha256": sample["image_sha256"],
            "stats": sample["stats"],
            "render": sample["render"],
        })).collect::<Vec<_>>(),
    });
    summary.as_object_mut().unwrap().insert("route_hash".to_string(), json!(stable_hash(&hash_payload)?));
    Ok(summary)
}

/// Write a route summary atomically.
pub fn write_evidence(path: impl AsRef<Path>, summary: &Value) -> Result<()> {
    if !summary.is_object() { return Err(KeystoneError::invalid("evidence summary must be a mapping")); }
    write_json_atomic(path, summary, true)
}

fn delta(before: Option<&Value>, after: Option<&Value>) -> Option<Value> {
    let number = |value: Option<&Value>| -> Option<f64> {
        match value {
            Some(Value::Number(n)) => n.as_f64(),
            _ => None,
        }
    };
    let (left, right) = (number(before)?, number(after)?);
    Some(json!(((right - left) * 1e6).round() / 1e6))
}

fn checkpoints(value: &Value) -> Result<Vec<&Value>> {
    value.as_object()
        .and_then(|obj| obj.get("checkpoints"))
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .ok_or_else(|| KeystoneError::invalid("evidence needs a 'checkpoints' list"))
}

/// Compare two route summaries checkpoint by checkpoint.
pub fn diff_evidence(before: &Value, after: &Value) -> Result<Value> {
    let old_items = checkpoints(before)?;
    let new_items = checkpoints(after)?;
    let old: std::collections::BTreeMap<&str, &Value> = old_items.iter()
        .filter_map(|item| item.get("label").and_then(Value::as_str).map(|label| (label, *item)))
        .collect();
    let new: std::collections::BTreeMap<&str, &Value> = new_items.iter()
        .filter_map(|item| item.get("label").and_then(Value::as_str).map(|label| (label, *item)))
        .collect();
    let mut comparisons = Vec::new();
    let mut changed = old.keys().any(|label| !new.contains_key(label))
        || new.keys().any(|label| !old.contains_key(label));
    for (label, first) in &old {
        let Some(second) = new.get(label) else { continue; };
        let image_changed = first.get("image_sha256") != second.get("image_sha256");
        let (comparison, values_changed) = {
            let mut comparison = json!({"label": label, "image_changed": image_changed});
            {
                let map = comparison.as_object_mut().unwrap();
                for field in STAT_FIELDS {
                    map.insert(format!("{field}_delta"), json!(delta(
                        first.get("stats").and_then(|s| s.get(field)),
                        second.get("stats").and_then(|s| s.get(field)),
                    ).unwrap_or(Value::Null)));
                }
                for field in ["draw_calls", "triangles", "overlay_calls"] {
                    map.insert(format!("{field}_delta"), json!(delta(
                        first.get("render").and_then(|s| s.get(field)),
                        second.get("render").and_then(|s| s.get(field)),
                    ).unwrap_or(Value::Null)));
                }
            }
            let values_changed = comparison.as_object().unwrap().values().any(|value| match value {
                Value::Number(n) => n.as_f64().map(|n| n != 0.0).unwrap_or(false),
                Value::Bool(flag) => *flag,
                _ => false,
            });
            (comparison, values_changed)
        };
        comparisons.push(comparison);
        if image_changed || values_changed { changed = true; }
    }
    comparisons.sort_by(|a, b| a["label"].as_str().unwrap_or("").cmp(b["label"].as_str().unwrap_or("")));
    Ok(json!({
        "schema": EVIDENCE_SCHEMA,
        "route": before.get("route").and_then(|r| r.get("name")).cloned().unwrap_or(Value::Null),
        "changed": changed,
        "missing": old.keys().filter(|label| !new.contains_key(**label)).collect::<Vec<_>>(),
        "added": new.keys().filter(|label| !old.contains_key(**label)).collect::<Vec<_>>(),
        "checkpoints": comparisons,
    }))
}

/// Build a capture route that drives the scene camera along a camera path.
pub fn camera_path_route(
    path: CameraPath, frames: usize, name: &str, checkpoints: Vec<Checkpoint>, step: f64,
) -> Result<Route> {
    if !step.is_finite() || step <= 0.0 { return Err(KeystoneError::invalid("camera path route step must be positive")); }
    let points = if checkpoints.is_empty() { vec![Checkpoint::new(frames, "final")?] } else { checkpoints };
    let stage = Box::new(move |frame: usize, scene: &mut Scene| {
        if let Ok(pose) = path.sample((frame - 1) as f64 * step) {
            scene.camera = pose.to_camera(Some(&scene.camera));
        }
    }) as Box<dyn FnMut(usize, &mut Scene)>;
    Route::new(name, frames, points, Some(stage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{frame_stats, report_schema};
    use crate::camera_path::CameraKey;
    use crate::math3d::{Quat, Vec3};
    use crate::persistence::read_json;

    #[test]
    fn captures_a_route_and_diffs_it() {
        let dir = std::env::temp_dir().join(format!("keystone_evidence_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut route = Route::new(
            "walk", 2, vec![Checkpoint::new(2, "end").unwrap()], None,
        ).unwrap();
        let mut scene = Scene::new("demo");
        let run = |_frame: usize, _scene: &mut Scene| -> Result<usize> { Ok(1) };
        let capture = |image: &Path, report: &Path| -> Result<Value> {
            fs::write(image, b"png").unwrap();
            let stats = frame_stats(&[200u8; 4], 1, 1, Vec3::ZERO, false)?;
            let doc = json!({
                "image": {"png_sha256": "abc"},
                "stats": stats,
                "scene": {"nodes": []},
            });
            write_json_atomic(report, &doc, false)?;
            Ok(doc)
        };
        let summary = capture_route(&mut route, &dir, &mut scene, run, capture).unwrap();
        assert_eq!(summary["frames_run"], 2);
        assert_eq!(summary["checkpoints"][0]["label"], "end");
        assert_eq!(summary["checkpoints"][0]["image"], "0002-end.png");
        assert_eq!(summary["route_hash"].as_str().unwrap().len(), 32);
        let identical = diff_evidence(&summary, &summary).unwrap();
        assert_eq!(identical["changed"], false);
        let mut other = summary.clone();
        other.as_object_mut().unwrap()["checkpoints"].as_array_mut().unwrap()[0]
            .as_object_mut().unwrap().insert("image_sha256".to_string(), json!("def"));
        let different = diff_evidence(&summary, &other).unwrap();
        assert_eq!(different["changed"], true);
        assert_eq!(different["checkpoints"][0]["image_changed"], true);
        write_evidence(dir.join("summary.json"), &summary).unwrap();
        assert!(read_json(dir.join("summary.json")).is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn camera_path_route_drives_scene_camera() {
        let path = CameraPath::new(vec![
            CameraKey::new(0.0, Vec3::ZERO, Quat::IDENTITY, 60.0).unwrap(),
            CameraKey::new(1.0, Vec3::RIGHT, Quat::IDENTITY, 60.0).unwrap(),
        ], false, None).unwrap();
        let mut route = camera_path_route(path, 2, "dolly", vec![], 0.5).unwrap();
        let mut scene = Scene::new("demo");
        if let Some(stage) = &mut route.stage { stage(2, &mut scene); }
        assert!(scene.camera.position.x > 0.0);
        assert_eq!(report_schema()["version"], 11);
    }
}
