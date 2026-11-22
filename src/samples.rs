//! A minimal game-agnostic sample: the rotating cube demo.
//! Port of `keystone.samples`.

use crate::camera::MAX_PITCH;
use crate::error::Result;
use crate::geometry::Material;
use crate::input::ActionState;
use crate::math3d::{Quat, Vec3};
use crate::particles::{Emitter, ParticleSystem};
use crate::physics::AABB;
use crate::plugin::GameModule;
use crate::primitives;
use crate::scene::{DirectionalLight, Node, PointLight, Scene, Transform};
use serde_json::{json, Value};

/// A rotating cube scene with a particle fountain; no game-specific rules.
pub struct CubeDemo {
    pub scene: Scene,
    pub particles: ParticleSystem,
    time: f64,
    floor: AABB,
}

impl Default for CubeDemo {
    fn default() -> Self {
        Self {
            scene: Scene::new("cube-demo"),
            particles: ParticleSystem::default(), time: 0.0,
            floor: AABB::new(Vec3::new(0.0, -0.05, 0.0), Vec3::new(10.0, 0.05, 10.0))
                .expect("valid floor"),
        }
    }
}

impl CubeDemo {
    pub fn new() -> Self { Self::default() }
}

impl GameModule for CubeDemo {
    fn name(&self) -> &str { "cube-demo" }

    fn build_scene(&self) -> Result<Scene> {
        let mut scene = Scene::new("cube-demo");
        scene.background = Vec3::new(0.035, 0.045, 0.07);
        scene.sky = Vec3::new(0.01, 0.015, 0.04);
        scene.ambient = Vec3::new(0.18, 0.2, 0.26);
        scene.fog_density = 0.01;
        scene.camera.position = Vec3::new(0.0, 3.5, 9.0);
        scene.camera.fov_y = 55.0;
        scene.camera.look_at(Vec3::new(0.0, 1.2, 0.0))?;
        scene.light = DirectionalLight::new(
            Vec3::new(-0.45, -1.0, -0.35), Vec3::new(1.0, 0.93, 0.82), 1.1,
        )?;
        scene.point_lights = vec![PointLight::new(
            Vec3::new(3.0, 4.0, 2.0), Vec3::new(0.4, 0.7, 1.0), 0.8, 12.0,
        )?];

        let cube = primitives::cube(1.4)?;
        let floor_mesh = primitives::plane(20.0)?;
        let orb_mesh = primitives::sphere(1.0, 24, 14)?;
        let mut floor_material = Material::default();
        floor_material.specular = 0.08;
        floor_material.shininess = 8.0;
        let colors = [
            Vec3::new(0.9, 0.4, 0.2),
            Vec3::new(0.2, 0.7, 0.8),
            Vec3::new(0.6, 0.45, 0.9),
        ];
        let floor_node = Node::new("floor").with_id("floor").unwrap()
            .with_mesh(floor_mesh).with_material(floor_material);
        scene.add(floor_node)?;
        for (index, color) in colors.iter().enumerate() {
            let mut material = Material::default();
            material.color = *color;
            material.specular = 0.4;
            material.shininess = 48.0;
            let mut node = Node::new(format!("cube-{index}"))
                .with_id(format!("cube-{index}"))?
                .with_transform(Transform::with_position(Vec3::new((index as f64 - 1.0) * 2.4, 0.75, 0.0))?)
                .with_mesh(cube.clone()).with_material(material);
            node.id = format!("cube-{index}");
            scene.add(node)?;
        }
        let mut orb_material = Material::default();
        orb_material.color = Vec3::new(0.95, 0.78, 0.3);
        orb_material.specular = 0.8;
        orb_material.shininess = 96.0;
        let orb = Node::new("orb").with_id("orb").unwrap()
            .with_transform(Transform::new(
                Vec3::new(0.0, 2.5, 0.0), Quat::IDENTITY, Vec3::new(0.7, 0.7, 0.7),
            )?)
            .with_mesh(orb_mesh).with_material(orb_material);
        scene.add(orb)?;
        Ok(scene)
    }

    fn update(&mut self, dt: f64, actions: &ActionState) -> Result<()> {
        self.time += dt;
        let mut emitter = Emitter::default();
        emitter.name = "fountain".to_string();
        emitter.rate = 0.0;
        emitter.lifetime = 1.6;
        emitter.speed = 1.8;
        emitter.spread = 0.45;
        emitter.gravity = Vec3::new(0.0, -2.2, 0.0);
        emitter.seed = 7;
        self.particles = ParticleSystem::new(4096)?;
        self.particles.add(emitter)?;
        self.particles.burst("fountain", 64, Some(Vec3::new(0.0, 1.5, 0.0)))?;
        self.particles.step(dt, &[self.floor], 0.45, 0.0, false)?;

        let axis = Vec3::new(0.3, 1.0, 0.1).normalized();
        let ids: Vec<String> = self.scene.nodes().iter()
            .filter(|node| node.name.starts_with("cube-"))
            .map(|node| node.id.clone()).collect();
        for (index, id) in ids.iter().enumerate() {
            if let Some(node) = self.scene.find_mut(id) {
                let mut transform = node.transform;
                transform.rotation = Quat::from_axis_angle(axis, self.time * 0.7 + index as f64 * 0.8)?;
                node.transform = transform;
            }
        }
        if let Some(orb) = self.scene.find_mut("orb") {
            orb.transform.position = Vec3::new(0.0, 2.5 + (self.time * 1.4).sin() * 0.2, 0.0);
        }
        self.scene.camera.move_by(actions.forward * dt * 4.0, actions.right * dt * 4.0, actions.up * dt * 4.0);
        self.scene.camera.rotate(
            actions.look_yaw.clamp(-MAX_PITCH, MAX_PITCH),
            actions.look_pitch.clamp(-MAX_PITCH, MAX_PITCH),
        );
        Ok(())
    }

    fn snapshot(&self) -> Value {
        let r = |value: f64, places: i32| {
            let f = 10f64.powi(places);
            (value * f).round() / f
        };
        json!({
            "time": r(self.time, 4),
            "camera": {
                "x": r(self.scene.camera.position.x, 3),
                "y": r(self.scene.camera.position.y, 3),
                "z": r(self.scene.camera.position.z, 3),
                "yaw": r(self.scene.camera.yaw, 4),
                "pitch": r(self.scene.camera.pitch, 4),
            },
        })
    }

    fn actions(&self) -> Value {
        json!({
            "axes": ["forward", "right", "up", "look_yaw", "look_pitch"],
            "buttons": ["sprint", "toggle_capture", "quit"],
        })
    }

    fn status(&self) -> String { "cube demo".to_string() }

    fn bind_input(&self, mapping: &mut crate::input::InputMap) -> Result<()> {
        mapping.bind("slot1", "1", None)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headless::run_simulation;

    #[test]
    fn cube_demo_builds_and_simulates() {
        let mut demo = CubeDemo::new();
        let scene = demo.build_scene().unwrap();
        assert!(scene.find("floor").is_some());
        assert!(scene.find("cube-0").is_some());
        assert!(scene.find("orb").is_some());
        let report = run_simulation(&mut demo, 2, &[], 0.5, false).unwrap();
        assert_eq!(report["game"], "cube-demo");
        assert_eq!(report["final"]["time"], 1.0);
    }
}
