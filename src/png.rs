//! Minimal, dependency-free PNG encoder (RGB8, stored deflate blocks).
//!
//! Used by the headless renderer so screenshots can be written without an
//! external image crate.

use crate::error::{KeystoneError, Result};
use std::path::Path;

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for byte in data {
        a = (a + *byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

/// Wrap raw bytes in a zlib stream using uncompressed (stored) blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
    } else {
        let mut offset = 0usize;
        while offset < data.len() {
            let len = (data.len() - offset).min(65535);
            let final_block = offset + len == data.len();
            out.push(if final_block { 0x01 } else { 0x00 });
            out.extend_from_slice(&(len as u16).to_le_bytes());
            out.extend_from_slice(&(!(len as u16)).to_le_bytes());
            out.extend_from_slice(&data[offset..offset + len]);
            offset += len;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Encode an RGB8 image (`width * height * 3` bytes) as a PNG file in memory.
pub fn encode_rgb8(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>> {
    let expected = (width as usize).checked_mul(height as usize)
        .and_then(|count| count.checked_mul(3))
        .ok_or_else(|| KeystoneError::invalid("image dimensions overflow"))?;
    if pixels.len() != expected {
        return Err(KeystoneError::invalid(format!(
            "pixel buffer has {} bytes, expected {expected}", pixels.len()
        )));
    }
    let mut raw = Vec::with_capacity(height as usize * (1 + width as usize * 3));
    for row in 0..height as usize {
        raw.push(0); // PNG filter type: None
        let start = row * width as usize * 3;
        raw.extend_from_slice(&pixels[start..start + width as usize * 3]);
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB, no interlace
    let mut png = Vec::with_capacity(1024 + raw.len());
    png.extend_from_slice(&SIGNATURE);
    png.extend_from_slice(&chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&chunk(b"IDAT", &zlib_stored(&raw)));
    png.extend_from_slice(&chunk(b"IEND", &[]));
    Ok(png)
}

/// Write an RGB8 image to a PNG file atomically.
pub fn save_rgb8(path: impl AsRef<Path>, width: u32, height: u32, pixels: &[u8]) -> Result<()> {
    let bytes = encode_rgb8(width, height, pixels)?;
    crate::persistence::write_bytes_atomic(path, &bytes)
}

/// Encode an RGBA8 image (`width * height * 4` bytes) as a PNG in memory.
pub fn encode_rgba8(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>> {
    let expected = (width as usize).checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| KeystoneError::invalid("image dimensions overflow"))?;
    if pixels.len() != expected {
        return Err(KeystoneError::invalid(format!(
            "pixel buffer has {} bytes, expected {expected}", pixels.len()
        )));
    }
    let mut raw = Vec::with_capacity(height as usize * (1 + width as usize * 4));
    for row in 0..height as usize {
        raw.push(0);
        let start = row * width as usize * 4;
        raw.extend_from_slice(&pixels[start..start + width as usize * 4]);
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
    let mut png = Vec::with_capacity(1024 + raw.len());
    png.extend_from_slice(&SIGNATURE);
    png.extend_from_slice(&chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&chunk(b"IDAT", &zlib_stored(&raw)));
    png.extend_from_slice(&chunk(b"IEND", &[]));
    Ok(png)
}

/// Write an RGBA8 image to a PNG file atomically.
pub fn save_rgba8(path: impl AsRef<Path>, width: u32, height: u32, pixels: &[u8]) -> Result<()> {
    let bytes = encode_rgba8(width, height, pixels)?;
    crate::persistence::write_bytes_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_header_and_structure() {
        let pixels = vec![255u8; 2 * 3 * 3];
        let png = encode_rgb8(2, 3, &pixels).unwrap();
        assert_eq!(&png[..8], &SIGNATURE);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 3);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        assert_eq!(png.len(), 89);
    }

    #[test]
    fn rejects_wrong_buffer_size() {
        assert!(encode_rgb8(2, 2, &[0; 4]).is_err());
    }
}
