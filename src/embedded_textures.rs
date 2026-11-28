//! Embedded image payloads and validated material texture slots.

use crate::error::{KeystoneError, Result};
use crate::texture::TextureData;
use base64::Engine;
use serde_json::{json, Value};

/// An image stored inside an imported asset.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedImage {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl EmbeddedImage {
    pub fn new(name: &str, mime: &str, bytes: Vec<u8>) -> Result<Self> {
        if name.trim().is_empty() { return Err(KeystoneError::invalid("embedded image name must be non-blank")); }
        if mime != "image/png" { return Err(KeystoneError::invalid("only embedded PNG images are supported")); }
        if bytes.is_empty() { return Err(KeystoneError::invalid("embedded image payload must be non-empty")); }
        Ok(Self { name: name.to_string(), mime: mime.to_string(), bytes })
    }

    pub fn report(&self) -> Value {
        json!({"name": self.name, "mime": self.mime, "bytes": self.bytes.len()})
    }
}

/// A slot binding a material channel to one embedded image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureSlot {
    pub name: String,
    pub image: String,
    pub uv_set: usize,
    pub wrap: String,
}

impl TextureSlot {
    pub fn new(name: &str, image: &str, uv_set: usize, wrap: &str) -> Result<Self> {
        if name.trim().is_empty() || image.trim().is_empty() {
            return Err(KeystoneError::invalid("texture slot name and image must be non-blank"));
        }
        if !matches!(wrap, "repeat" | "clamp") {
            return Err(KeystoneError::invalid("texture slot wrap must be repeat or clamp"));
        }
        Ok(Self { name: name.to_string(), image: image.to_string(), uv_set, wrap: wrap.to_string() })
    }

    pub fn report(&self) -> Value {
        json!({
            "name": self.name, "image": self.image,
            "uv_set": self.uv_set, "wrap": self.wrap,
        })
    }
}

/// Encode bytes as a data URI for glTF-style embedded images.
pub fn data_uri(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Decode a data URI produced by the data_uri helper.
pub fn decode_data_uri(uri: &str) -> Result<Vec<u8>> {
    let encoded = uri.strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .map(|(_, payload)| payload)
        .ok_or_else(|| KeystoneError::invalid("invalid data URI"))?;
    base64::engine::general_purpose::STANDARD.decode(encoded)
        .map_err(|error| KeystoneError::invalid(format!("invalid base64 payload: {error}")))
}

/// Decode an embedded PNG into RGBA8 texture data.
pub fn decode_embedded(image: &EmbeddedImage) -> Result<TextureData> {
    if image.mime != "image/png" {
        return Err(KeystoneError::invalid("only embedded PNG images can be decoded"));
    }
    TextureData::from_png_bytes(&image.bytes, &image.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_wrap_vocabulary_is_closed() {
        assert!(TextureSlot::new("a", "b", 0, "clamp").is_ok());
        assert!(TextureSlot::new("a", "b", 0, "repeat").is_ok());
        assert!(TextureSlot::new("a", "b", 0, "other").is_err());
    }

    #[test]
    fn data_uri_prefix_is_stable() {
        let uri = data_uri("image/png", b"abc");
        assert!(uri.starts_with("data:image/png;base64,"));
    }
}
