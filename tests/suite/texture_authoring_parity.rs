//! Deterministic texture/material authoring and content-pipeline wiring.

use keystone as k;
use k::asset_server::{LoadState, TextureServer};
use k::content_pipeline::load_texture_content;
use k::texture::TextureData;
use k::texture_authoring::{
    build_mips, encode_rgba_png, pack_atlas, save_rgba_png, MaterialSlots, MAX_MIP_LEVELS,
};

fn tex(name: &str, width: usize, height: usize) -> TextureData {
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            rgba.push(((x * 37 + y * 11) % 256) as u8);
            rgba.push(((y * 29 + x * 7) % 256) as u8);
            rgba.push(128);
            rgba.push(255);
        }
    }
    TextureData::new(width, height, rgba, name).unwrap()
}

fn average(source: &TextureData, x: usize, y: usize) -> [u8; 4] {
    let mut sums = [0f64; 4];
    for dy in 0..2 {
        for dx in 0..2 {
            let base = ((y * 2 + dy) * source.width + x * 2 + dx) * 4;
            for channel in 0..4 { sums[channel] += source.rgba[base + channel] as f64; }
        }
    }
    let mut out = [0u8; 4];
    for channel in 0..4 { out[channel] = (sums[channel] / 4.0).round() as u8; }
    out
}

#[test]
fn mip_chain_halves_dimensions_and_is_reproducible() {
    let source = tex("stone", 4, 4);
    let chain = build_mips(&source, 3).unwrap();
    assert_eq!(chain.levels.len(), 3);
    assert_eq!((chain.levels[1].width, chain.levels[1].height), (2, 2));
    assert_eq!((chain.levels[2].width, chain.levels[2].height), (1, 1));
    for channel in 0..4 {
        assert_eq!(chain.levels[1].rgba[channel], average(&source, 0, 0)[channel]);
    }
    assert_eq!(chain, build_mips(&source, 3).unwrap());
    assert_eq!(chain.report()["levels"].as_array().unwrap().len(), 3);
    assert!(build_mips(&source, 0).is_err());
    assert!(build_mips(&source, MAX_MIP_LEVELS + 1).is_err());
}

#[test]
fn mipmaps_premultiply_alpha_to_avoid_dark_halos() {
    let mut rgba = Vec::new();
    rgba.extend_from_slice(&[255, 0, 0, 255]);
    rgba.extend_from_slice(&[0, 0, 0, 0]);
    rgba.extend_from_slice(&[0, 0, 0, 0]);
    rgba.extend_from_slice(&[255, 0, 0, 255]);
    let source = TextureData::new(2, 2, rgba, "flare").unwrap();
    let chain = build_mips(&source, 2).unwrap();
    let pixel = &chain.levels[1].rgba[0..4];
    assert_eq!(pixel[3], 128);
    assert!(pixel[0] > 200);
}

#[test]
fn atlas_is_sorted_nonoverlapping_and_survives_png_round_trip() {
    let textures = vec![tex("b", 2, 2), tex("a", 2, 2), tex("c", 2, 2)];
    let atlas = pack_atlas(&textures, 1).unwrap();
    let names: Vec<&str> = atlas.regions.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["a", "b", "c"]);
    assert!(atlas.width.is_power_of_two() && atlas.height.is_power_of_two());
    for region in &atlas.regions {
        let source = textures.iter().find(|t| t.name == region.name).unwrap();
        for y in 0..region.height {
            for x in 0..region.width {
                let destination = ((region.y + y) * atlas.width + region.x + x) * 4;
                let origin = (y * source.width + x) * 4;
                assert_eq!(&atlas.rgba[destination..destination + 4], &source.rgba[origin..origin + 4]);
            }
        }
    }
    assert_eq!(atlas, pack_atlas(&textures, 1).unwrap());
    let uv = atlas.uv("a").unwrap();
    assert!(uv.iter().all(|value| *value >= 0.0 && *value <= 1.0));
    assert!(atlas.region("missing").is_none());
    let bytes = encode_rgba_png(&atlas.texture()).unwrap();
    assert_eq!(&bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let decoded = TextureData::from_png_bytes(&bytes, "roundtrip").unwrap();
    assert_eq!(decoded.rgba, atlas.rgba);
    let path = std::env::temp_dir().join(format!("keystone_atlas_{}.png", std::process::id()));
    save_rgba_png(&path, &atlas.texture()).unwrap();
    assert_eq!(TextureData::from_png(&path).unwrap().rgba, atlas.rgba);
    let _ = std::fs::remove_file(path);
}

#[test]
fn material_slots_are_validated_against_atlas_regions() {
    let atlas = pack_atlas(&[tex("a", 2, 2), tex("b", 2, 2)], 1).unwrap();
    let good = MaterialSlots::new(vec![("albedo".to_string(), "a".to_string())]).unwrap();
    assert!(good.validate(&atlas).is_ok());
    assert_eq!(good.report()["slots"]["albedo"], "a");
    let missing = MaterialSlots::new(vec![("normal".to_string(), "n".to_string())]).unwrap();
    assert!(missing.validate(&atlas).is_err());
    assert!(MaterialSlots::new(vec![("bogus".to_string(), "a".to_string())]).is_err());
    assert!(MaterialSlots::new(vec![
        ("albedo".to_string(), "a".to_string()), ("albedo".to_string(), "b".to_string()),
    ]).is_err());
    assert!(MaterialSlots::new(vec![("albedo".to_string(), " ".to_string())]).is_err());
}

fn temp_texture(name: &str) -> String {
    let path = std::env::temp_dir().join(format!("keystone_auth_{}_{}.png", name, std::process::id()));
    save_rgba_png(&path, &tex(name, 2, 2)).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn texture_server_resolves_authored_pngs() {
    let first = temp_texture("one");
    let second = temp_texture("two");
    let mut server = TextureServer::new();
    let a = server.load(&first);
    let b = server.load(&second);
    assert_eq!(server.state(a.clone()), Some(LoadState::Queued));
    assert_eq!(server.update_png(), 2);
    assert_eq!(server.state(a.clone()), Some(LoadState::Ready));
    assert_eq!(server.state(b.clone()), Some(LoadState::Ready));
    assert_eq!(server.get(a).unwrap().rgba, tex("one", 2, 2).rgba);
    let _ = std::fs::remove_file(first);
    let _ = std::fs::remove_file(second);
}

#[test]
fn content_pipeline_authors_textures_through_the_asset_server() {
    let first = temp_texture("a");
    let second = temp_texture("b");
    let entries = vec![("a".to_string(), first.clone()), ("b".to_string(), second.clone())];
    let slots = MaterialSlots::new(vec![("albedo".to_string(), "a".to_string())]).unwrap();
    let authored = load_texture_content(&entries, &slots, 2, 1).unwrap();
    assert_eq!(authored.report["textures"], 2);
    assert_eq!(authored.report["atlas"]["regions"], 2);
    assert_eq!(authored.mips.levels.len(), 2);
    assert!(!authored.png.is_empty());
    let missing = std::env::temp_dir().join(format!("keystone_missing_{}.png", std::process::id()));
    assert!(load_texture_content(&[("bad".to_string(), missing.to_string_lossy().into_owned())], &slots, 2, 1).is_err());
    let _ = std::fs::remove_file(first);
    let _ = std::fs::remove_file(second);
}
