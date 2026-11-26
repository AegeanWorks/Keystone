//! Failing-first contract tests for the PBR shading cycle.
//!
//! These run with default features: no GPU adapter, no network, no ledger.

use keystone::geometry::Material;
use keystone::math3d::Vec3;
use keystone::pbr::{
    distribution_ggx, fresnel_schlick, geometry_schlick_ggx, lights_from_scene, shade, shade_direct,
    tone_map, LightSample, PbrUniforms, Surface, ToneMapping,
};
use keystone::scene::Scene;

fn vec(value: f64) -> Vec3 { Vec3::new(value, value, value) }

#[test]
fn ggx_pdf_peaks_at_normal_and_respects_roughness_bounds() {
    let rough = distribution_ggx(1.0, 0.9);
    let smooth = distribution_ggx(1.0, 0.1);
    assert!(smooth > rough, "smooth surfaces have a sharper specular lobe");
    for n_dot_h in [0.1, 0.3, 0.6, 0.9] {
        assert!(distribution_ggx(n_dot_h, 0.5) <= distribution_ggx(1.0, 0.5));
    }
    assert!(distribution_ggx(0.0, 0.5) < distribution_ggx(1.0, 0.5));
    assert!(geometry_schlick_ggx(0.5, 0.5) > 0.0);
    assert!(geometry_schlick_ggx(0.5, 0.5) <= 1.0);
}

#[test]
fn metallic_kills_diffuse_and_fresnel_f0_matches_dielectric() {
    let f0 = vec(0.04);
    assert!((fresnel_schlick(1.0, f0).x - 0.04).abs() < 1e-9);
    // Schlick: normal incidence returns F0, grazing incidence returns 1.0.
    assert!((fresnel_schlick(0.0, f0).x - 1.0).abs() < 1e-9);
    assert!((fresnel_schlick(0.0, Vec3::new(0.8, 0.1, 0.1)).x - 1.0).abs() < 1e-9);

    let n = Vec3::UP;
    let v = Vec3::UP;
    let light = LightSample::new(Vec3::UP, vec(1.0)).unwrap();
    let dielectric = Surface::new(Vec3::new(1.0, 0.0, 0.0), 0.0, 1.0, Vec3::ZERO).unwrap();
    let metal = Surface::new(Vec3::new(1.0, 0.0, 0.0), 1.0, 1.0, Vec3::ZERO).unwrap();
    let diffuse_result = shade_direct(&dielectric, n, v, &light).unwrap();
    let metal_result = shade_direct(&metal, n, v, &light).unwrap();
    assert!(diffuse_result.x > metal_result.x,
            "dielectric diffuse albedo must exceed metal at this incidence");
}

#[test]
fn point_light_addition_and_shadow_visibility_change_output() {
    let surface = Surface::new(Vec3::new(0.8, 0.8, 0.8), 0.0, 0.7, Vec3::ZERO).unwrap();
    let n = Vec3::UP;
    let v = Vec3::UP;
    let directional = LightSample::new(Vec3::UP, vec(1.0)).unwrap();
    let point = LightSample::new(Vec3::new(0.3, 0.8, 0.0).normalized(), vec(0.8)).unwrap();

    let one = shade(&surface, n, v, &[directional]).unwrap();
    let two = shade(&surface, n, v, &[directional, point]).unwrap();
    assert!(two.x > one.x, "adding a point light must increase luminance");

    let shadowed = LightSample::new(Vec3::UP, vec(1.0)).unwrap().with_visibility(0.0).unwrap();
    let dark = shade(&surface, n, v, &[shadowed]).unwrap();
    assert!(dark.x < one.x, "zero visibility must darken the surface");

    let mut scene = Scene::new("lights");
    let lights = lights_from_scene(&scene, Vec3::ZERO).unwrap();
    assert_eq!(lights.len(), 1, "a scene with no point lights has one directional sample");
    assert!((lights[0].direction.length() - 1.0).abs() < 1e-9);
    scene.point_lights.push(
        keystone::scene::PointLight::new(
            Vec3::new(1.0, 2.0, 3.0), Vec3::ONE, 1.0, 10.0,
        ).unwrap(),
    );
    assert_eq!(lights_from_scene(&scene, Vec3::ZERO).unwrap().len(), 2);
}

#[test]
fn emissive_survives_zero_lights_and_tone_mapping_is_bounded() {
    let emissive = Vec3::new(0.05, 0.1, 0.15);
    let surface = Surface::new(Vec3::ONE, 0.0, 0.5, emissive).unwrap();
    let result = shade(&surface, Vec3::UP, Vec3::UP, &[]).unwrap();
    assert!((result.x - emissive.x).abs() < 1e-9);
    assert!((result.y - emissive.y).abs() < 1e-9);

    assert_eq!(tone_map(vec(1.0), ToneMapping::None, 1.0).unwrap().x, 1.0);
    assert!((tone_map(vec(2.0), ToneMapping::None, 1.0).unwrap().x - 1.0).abs() < 1e-9);
    let reinhard = tone_map(vec(1.0), ToneMapping::Reinhard, 1.0).unwrap().x;
    assert!((reinhard - 0.5).abs() < 1e-9);
    let aces = tone_map(vec(1.0), ToneMapping::Aces, 1.0).unwrap().x;
    assert!(aces > 0.7 && aces < 1.0, "ACES must compress highlights: {aces}");
    for value in [0.0, 0.5, 1.0, 4.0] {
        for mapping in [ToneMapping::None, ToneMapping::Reinhard, ToneMapping::Aces] {
            let mapped = tone_map(vec(value), mapping, 1.0).unwrap();
            assert!((0.0..=1.0).contains(&mapped.x));
        }
    }
    assert!(tone_map(vec(1.0), ToneMapping::Aces, -1.0).is_err());
}

#[test]
fn pbr_uniform_pack_and_material_conversion() {
    let material = Material::new(Vec3::new(0.2, 0.4, 0.6), 0.35, 32.0, 0.0, 0.25, 0.4, Vec3::ZERO).unwrap();
    let surface = Surface::from_material(&material).unwrap();
    assert!((surface.metallic - 0.25).abs() < 1e-9);
    assert!((surface.roughness - 0.4).abs() < 1e-9);

    let uniforms = PbrUniforms::new(surface, Vec3::UP, Vec3::UP).unwrap();
    let packed = uniforms.pack();
    assert_eq!(packed.len(), 128);
    assert!((packed[32] - 0.2).abs() < 1e-6);
    assert!((packed[35] - 0.25).abs() < 1e-6);
    assert!(Surface::new(Vec3::ONE, -0.1, 0.5, Vec3::ZERO).is_err());
    assert!(Surface::new(Vec3::ONE, 0.1, 2.0, Vec3::ZERO).is_err());
}

#[test]
fn pbr_opacity_uses_the_reserved_uniform_slot_without_changing_layout() {
    let opaque = Surface::new(Vec3::ONE, 0.0, 0.5, Vec3::ZERO).unwrap();
    assert_eq!(opaque.opacity, 1.0);
    let transparent = opaque.with_opacity(0.4).unwrap();
    let packed = PbrUniforms::new(transparent, Vec3::UP, Vec3::UP).unwrap().pack();
    assert_eq!(packed.len(), 128);
    assert!((packed[59] - 0.4).abs() < 1e-6);
    for invalid in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
        assert!(opaque.with_opacity(invalid).is_err());
    }
    let material = Material::default().with_opacity(0.25).unwrap();
    assert_eq!(Surface::from_material(&material).unwrap().opacity, 0.25);
}
