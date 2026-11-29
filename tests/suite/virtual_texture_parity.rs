//! Deterministic virtual-texture feedback and streaming contracts.

use keystone as k;
use k::texture::TextureData;
use k::virtual_texture::{sample_virtual, PageCache, VirtualTexture, VirtualTextureAtlas};

fn texture() -> VirtualTexture {
    VirtualTexture::new("terrain", 64, 64, 16, 3, 8).unwrap()
}

fn base() -> TextureData {
    TextureData::checker(64, [0.15, 0.35, 0.6], [0.85, 0.7, 0.25], 16, "terrain-base").unwrap()
}

fn feedback(tex: &VirtualTexture) -> Vec<k::virtual_texture::PageKey> {
    tex.feedback(&[(0.1, 0.1, 0.0, 0.0), (0.8, 0.8, 0.0, 0.0), (0.1, 0.1, 0.0, 0.0)])
}

#[test]
fn feedback_pages_and_cache_serialize() {
    let tex = texture();
    let requests = feedback(&tex);
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[0], requests[1]);
    let mut cache = PageCache::new(8).unwrap();
    let update = cache.update(&tex, &requests).unwrap();
    assert_eq!(update.admitted.len(), 2);
    assert!(update.evicted.is_empty());
    assert_eq!(PageCache::from_json(&cache.to_json()).unwrap(), cache);
    assert_eq!(cache.update(&tex, &requests).unwrap().admitted.len(), 0);
    assert_eq!(cache.report()["resident"], 2);
}

#[test]
fn feedback_selects_coarser_mips() {
    let tex = texture();
    let near = tex.feedback(&[(0.5, 0.5, 0.001, 0.001)]);
    let far = tex.feedback(&[(0.5, 0.5, 0.4, 0.4)]);
    assert!(near[0].mip < far[0].mip);
    assert!(tex.feedback(&[(-0.5, 2.0, 0.0, 0.0)])[0].mip >= near[0].mip);
}

#[test]
fn lru_eviction_replays_identically() {
    let tex = texture();
    let pages = tex.feedback(&[(0.1, 0.1, 0.0, 0.0), (0.8, 0.8, 0.0, 0.0), (0.8, 0.2, 0.0, 0.0)]);
    let mut cache = PageCache::new(2).unwrap();
    cache.update(&tex, &pages[..2]).unwrap();
    let mut replay = PageCache::from_json(&cache.to_json()).unwrap();
    let update = cache.update(&tex, &pages[2..]).unwrap();
    assert_eq!(update.evicted.len(), 1);
    assert_eq!(cache.report()["resident"], 2);
    assert_eq!(replay.update(&tex, &pages[2..]).unwrap().evicted, update.evicted);
    assert!(PageCache::new(0).is_err());
}

#[test]
fn virtual_sampling_matches_source_texture() {
    let tex = texture();
    let base = base();
    let mut cache = PageCache::new(16).unwrap();
    let all: Vec<_> = (0..4).flat_map(|y| (0..4).map(move |x| k::virtual_texture::PageKey {
        mip: 0, x, y })).collect();
    cache.update(&tex, &all).unwrap();
    let atlas = VirtualTextureAtlas::build(&tex, &cache, &base).unwrap();
    assert_eq!(atlas.texture.rgba.len(), atlas.texture.width * atlas.texture.height * 4);
    for (u, v) in [(0.1, 0.2), (0.5, 0.5), (0.9, 0.8)] {
        let x = (u * base.width as f64) as usize;
        let y = (v * base.height as f64) as usize;
        let expected = &base.rgba[(y * base.width + x) * 4..(y * base.width + x) * 4 + 4];
        assert_eq!(sample_virtual(&atlas.texture, &tex, &cache, u, v).unwrap()[..], expected[..]);
    }
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_virtual_texture_sampling_changes_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let tex = texture();
    let base = base();
    let mut cache = PageCache::new(8).unwrap();
    let first_pages = tex.feedback(&[(0.1, 0.1, 0.0, 0.0), (0.8, 0.1, 0.0, 0.0)]);
    cache.update(&tex, &first_pages).unwrap();
    let atlas = VirtualTextureAtlas::build(&tex, &cache, &base).unwrap();
    let first = device.render_virtual_texture(&tex, &cache, &atlas, 64, 48).unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert_eq!(first, device.render_virtual_texture(&tex, &cache, &atlas, 64, 48).unwrap());
    let mut other = PageCache::new(8).unwrap();
    other.update(&tex, &tex.feedback(&[(0.8, 0.1, 0.0, 0.0)])).unwrap();
    let second = device.render_virtual_texture(&tex, &other, &atlas, 64, 48).unwrap();
    assert_ne!(first, second, "different page tables must change sampled pixels");
}

