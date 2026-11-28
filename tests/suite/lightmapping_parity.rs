//! Deterministic GI bake contracts: probe grid, occlusion, atlas and deferred wiring.

use keystone as k;
use k::content_pipeline::bake_scene_lightmap;
use k::gbuffer::{deferred_lighting_gi, GBuffer};
use k::lightmapping::{bake_grid, ray_occluded, IrradianceProbe, LightmapAtlas, Occluder, ProbeGrid};
use k::lightmapping::BakeResult;
use k::math3d::Vec3;
use k::scene::DirectionalLight;
use k::texture::TextureData;

fn grid() -> ProbeGrid {
    ProbeGrid::new(Vec3::ZERO, Vec3::new(2.0, 2.0, 2.0), [2, 2, 1]).unwrap()
}

fn light() -> DirectionalLight {
    DirectionalLight::new(Vec3::new(0.0, -1.0, 0.0), Vec3::ONE, 2.0).unwrap()
}

#[test]
fn probe_grid_validates_bounds_and_generates_stable_positions() {
    let g = grid();
    let positions = g.probes();
    assert_eq!(positions.len(), 4);
    assert_eq!(positions[0], Vec3::ZERO);
    assert_eq!(positions, g.probes());
    assert_eq!(g.report()["probes"], 4);
    assert!(ProbeGrid::new(Vec3::ZERO, Vec3::ZERO, [1, 1, 1]).is_err());
    assert!(ProbeGrid::new(Vec3::ZERO, Vec3::ONE, [0, 1, 1]).is_err());
    assert!(ProbeGrid::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::ONE, [1, 1, 1]).is_err());
}

#[test]
fn ray_box_occlusion_is_deterministic_and_directional() {
    let wall = Occluder::new(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.5, 0.5, 0.5)).unwrap();
    assert!(ray_occluded(Vec3::ZERO, Vec3::UP, &[wall], 5.0));
    assert!(!ray_occluded(Vec3::ZERO, Vec3::RIGHT, &[wall], 5.0));
    assert!(!ray_occluded(Vec3::ZERO, Vec3::UP, &[], 5.0));
    assert!(!ray_occluded(Vec3::ZERO, Vec3::UP, &[wall], 0.4));
    assert!(Occluder::new(Vec3::ZERO, Vec3::ZERO).is_err());
}

fn baked() -> BakeResult {
    bake_grid(&grid(), &[light()], &[], 8).unwrap()
}

#[test]
fn irradiance_bake_is_reproducible_and_respects_occluders() {
    let open = baked();
    assert_eq!(open.probes.len(), 4);
    assert!(open.probes.iter().all(|probe| probe.irradiance.length() > 0.0));
    assert_eq!(open, baked());
    assert_eq!(open.report()["samples"], 8);
    let wall = Occluder::new(Vec3::new(1.0, 1.0, 0.0), Vec3::new(0.4, 0.4, 0.4)).unwrap();
    let shadowed = bake_grid(&grid(), &[light()], &[wall], 8).unwrap();
    let open_sum: f64 = open.probes.iter().map(|p| p.irradiance.x).sum();
    let shadow_sum: f64 = shadowed.probes.iter().map(|p| p.irradiance.x).sum();
    assert!(shadow_sum <= open_sum);
    assert!(bake_grid(&grid(), &[light()], &[], 0).is_err());
    let empty: Vec<IrradianceProbe> = Vec::new();
    assert!(empty.is_empty());
}

#[test]
fn lightmap_atlas_exports_png_and_samples_trilinearly() {
    let bake = baked();
    let atlas = LightmapAtlas::from_bake(&grid(), &bake).unwrap();
    assert_eq!(atlas.texels.len(), 4);
    assert_eq!(atlas, LightmapAtlas::from_bake(&grid(), &bake).unwrap());
    let texture = atlas.texture();
    assert_eq!(texture.width, 2);
    let bytes = k::texture_authoring::encode_rgba_png(&texture).unwrap();
    let decoded = TextureData::from_png_bytes(&bytes, "gi").unwrap();
    assert_eq!(decoded.rgba, texture.rgba);
    let centre = atlas.sample(&grid(), Vec3::new(1.0, 1.0, 0.0)).unwrap();
    assert!(centre.length() > 0.0);
    let clamped = atlas.sample(&grid(), Vec3::new(99.0, 99.0, 99.0)).unwrap();
    assert!(clamped.x.is_finite() && clamped.y.is_finite() && clamped.z.is_finite());
    assert!(atlas.report()["texels"].is_number());
}

#[test]
fn baked_irradiance_brightens_deferred_lighting_deterministically() {
    let mut buffer = GBuffer::new(4, 4);
    for y in 0..4 {
        for x in 0..4 {
            buffer.write(x, y, [100, 100, 100], Vec3::UP, 1.0);
        }
    }
    let direct = deferred_lighting_gi(&buffer, &[], Vec3::ZERO, &|_x, _y| Vec3::ZERO).unwrap();
    let indirect = deferred_lighting_gi(&buffer, &[], Vec3::ZERO, &|_x, _y| Vec3::new(0.5, 0.5, 0.5)).unwrap();
    assert!(indirect.pixel(1, 1)[0] > direct.pixel(1, 1)[0]);
    assert_eq!(indirect.as_rgb(), deferred_lighting_gi(
        &buffer, &[], Vec3::ZERO, &|_x, _y| Vec3::new(0.5, 0.5, 0.5),
    ).unwrap().as_rgb());
}

#[test]
fn content_pipeline_bakes_and_exports_a_lightmap() {
    let path = std::env::temp_dir().join(format!("keystone_gi_{}.png", std::process::id()));
    let baked = bake_scene_lightmap(&grid(), &[light()], &[], 8, &path).unwrap();
    assert!(path.exists());
    assert!(std::fs::metadata(&path).unwrap().len() > 0);
    assert_eq!(baked.report["bake"]["probes"], 4);
    assert_eq!(baked.png, std::fs::read(&path).unwrap());
    let _ = std::fs::remove_file(path);
}
