//! Deterministic, CPU-only perceptual image metrics with replayable state.
//!
//! Compares RGB frame buffers against a golden image using MAE, MSE/PSNR and
//! global SSIM over luma. No GPU or external image crate is involved.

use crate::error::{KeystoneError, Result};
use serde_json::{json, Value};
use std::borrow::Borrow;

/// Serializable thresholds and frame geometry for image comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageMetricSettings {
    pub width: usize,
    pub height: usize,
    pub max_channel: f64,
    pub k1: f64,
    pub k2: f64,
    pub max_mae: f64,
    pub min_psnr: f64,
    pub min_ssim: f64,
    pub ceiling_psnr: f64,
}

impl ImageMetricSettings {
    pub fn new(
        width: usize,
        height: usize,
        max_channel: f64,
        k1: f64,
        k2: f64,
        max_mae: f64,
        min_psnr: f64,
        min_ssim: f64,
        ceiling_psnr: f64,
    ) -> Result<Self> {
        if width == 0 || height == 0
            || !max_channel.is_finite() || max_channel <= 0.0
            || !k1.is_finite() || k1 <= 0.0
            || !k2.is_finite() || k2 <= 0.0
            || !max_mae.is_finite() || max_mae <= 0.0
            || !min_psnr.is_finite() || min_psnr <= 0.0
            || !min_ssim.is_finite() || min_ssim <= 0.0
            || !ceiling_psnr.is_finite() {
            return Err(KeystoneError::invalid("image metric settings are invalid"));
        }
        Ok(Self {
            width,
            height,
            max_channel,
            k1,
            k2,
            max_mae,
            min_psnr,
            min_ssim,
            ceiling_psnr,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "max_channel": self.max_channel,
            "k1": self.k1,
            "k2": self.k2,
            "max_mae": self.max_mae,
            "min_psnr": self.min_psnr,
            "min_ssim": self.min_ssim,
            "ceiling_psnr": self.ceiling_psnr,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        Self::new(
            value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize,
            value.get("max_channel").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("k1").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("k2").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("max_mae").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("min_psnr").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("min_ssim").and_then(Value::as_f64).unwrap_or(f64::NAN),
            value.get("ceiling_psnr").and_then(Value::as_f64).unwrap_or(f64::NAN),
        )
    }

    pub fn report(&self) -> Value {
        json!({"width": self.width, "height": self.height, "min_ssim": self.min_ssim})
    }
}

/// A named RGB golden frame, stored as width * height * 3 bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct GoldenImage {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl GoldenImage {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "width": self.width,
            "height": self.height,
            "pixels": self.pixels,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let name = value.get("name").and_then(Value::as_str)
            .ok_or_else(|| KeystoneError::invalid("golden image name is required"))?
            .to_string();
        let width = value.get("width").and_then(Value::as_u64).unwrap_or(0) as usize;
        let height = value.get("height").and_then(Value::as_u64).unwrap_or(0) as usize;
        let pixels = decode_pixels(value.get("pixels"))?;
        let expected = frame_len(width, height)?;
        if pixels.len() != expected {
            return Err(KeystoneError::invalid("golden image has wrong pixel count"));
        }
        Ok(Self { name, width, height, pixels })
    }
}

/// Perceptual metrics for one golden-vs-actual comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageMetrics {
    pub mae: f64,
    pub mse: f64,
    pub psnr: f64,
    pub ssim: f64,
    pub pass: bool,
}

impl ImageMetrics {
    fn to_json(&self) -> Value {
        json!({
            "mae": self.mae,
            "mse": self.mse,
            "psnr": self.psnr,
            "ssim": self.ssim,
            "pass": self.pass,
        })
    }

    fn from_json(value: &Value) -> Result<Self> {
        let mae = value.get("mae").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mse = value.get("mse").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let psnr = value.get("psnr").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let ssim = value.get("ssim").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let pass = value.get("pass").and_then(Value::as_bool).unwrap_or(false);
        if !mae.is_finite() || !mse.is_finite() || !psnr.is_finite() || !ssim.is_finite() {
            return Err(KeystoneError::invalid("image metrics must be finite"));
        }
        Ok(Self { mae, mse, psnr, ssim, pass })
    }
}

/// Replayable runtime holding a golden frame and the latest comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct VisualRegressionRuntime {
    settings: ImageMetricSettings,
    golden: GoldenImage,
    actual: Vec<u8>,
    metrics: ImageMetrics,
    tick: u64,
}

fn frame_len(width: usize, height: usize) -> Result<usize> {
    width.checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| KeystoneError::invalid("image dimensions overflow"))
}

fn decode_pixels(value: Option<&Value>) -> Result<Vec<u8>> {
    let array = value
        .and_then(Value::as_array)
        .ok_or_else(|| KeystoneError::invalid("image pixels must be an array"))?;
    array.iter().map(|entry| {
        let raw = entry.as_u64()
            .ok_or_else(|| KeystoneError::invalid("image pixels must be integral bytes"))?;
        u8::try_from(raw)
            .map_err(|_| KeystoneError::invalid("image pixel byte is out of range"))
    }).collect()
}

/// Deterministic perceptual comparison of two RGB byte buffers.
pub fn compare(
    settings: &ImageMetricSettings,
    golden: &[u8],
    actual: &[u8],
) -> Result<ImageMetrics> {
    let expected = frame_len(settings.width, settings.height)?;
    if golden.len() != expected || actual.len() != expected {
        return Err(KeystoneError::invalid(
            "image buffers must have width * height * 3 bytes",
        ));
    }

    let channels = expected as f64;
    let mut abs_error = 0.0f64;
    let mut squared_error = 0.0f64;
    for (expected_byte, actual_byte) in golden.iter().zip(actual.iter()) {
        let delta = *expected_byte as f64 - *actual_byte as f64;
        abs_error += delta.abs();
        squared_error += delta * delta;
    }
    let mae = abs_error / (channels * settings.max_channel);
    let mse = squared_error / channels;
    let psnr = if mse == 0.0 {
        settings.ceiling_psnr
    } else {
        10.0 * (settings.max_channel * settings.max_channel / mse).log10()
    };

    let pixels = settings.width * settings.height;
    let to_luma = |pixel: usize| -> f64 {
        let base = pixel * 3;
        0.299 * golden[base] as f64
            + 0.587 * golden[base + 1] as f64
            + 0.114 * golden[base + 2] as f64
    };
    let to_luma_actual = |pixel: usize| -> f64 {
        let base = pixel * 3;
        0.299 * actual[base] as f64
            + 0.587 * actual[base + 1] as f64
            + 0.114 * actual[base + 2] as f64
    };
    let mut sum_golden = 0.0f64;
    let mut sum_actual = 0.0f64;
    for pixel in 0..pixels {
        sum_golden += to_luma(pixel);
        sum_actual += to_luma_actual(pixel);
    }
    let mean_golden = sum_golden / pixels as f64;
    let mean_actual = sum_actual / pixels as f64;
    let mut var_golden = 0.0f64;
    let mut var_actual = 0.0f64;
    let mut covariance = 0.0f64;
    for pixel in 0..pixels {
        let delta_golden = to_luma(pixel) - mean_golden;
        let delta_actual = to_luma_actual(pixel) - mean_actual;
        var_golden += delta_golden * delta_golden;
        var_actual += delta_actual * delta_actual;
        covariance += delta_golden * delta_actual;
    }
    var_golden /= pixels as f64;
    var_actual /= pixels as f64;
    covariance /= pixels as f64;

    let c1 = (settings.k1 * settings.max_channel).powi(2);
    let c2 = (settings.k2 * settings.max_channel).powi(2);
    let ssim = ((2.0 * mean_golden * mean_actual + c1) * (2.0 * covariance + c2))
        / ((mean_golden * mean_golden + mean_actual * mean_actual + c1)
            * (var_golden + var_actual + c2));

    let pass = mae <= settings.max_mae
        && psnr >= settings.min_psnr
        && ssim >= settings.min_ssim;
    if !mae.is_finite() || !mse.is_finite() || !psnr.is_finite() || !ssim.is_finite() {
        return Err(KeystoneError::invalid("image metrics are not finite"));
    }
    Ok(ImageMetrics { mae, mse, psnr, ssim, pass })
}

impl VisualRegressionRuntime {
    /// Builds a runtime around golden; settings may be passed by value or reference.
    pub fn new<S, G>(settings: S, golden: G) -> Result<Self>
    where
        S: Borrow<ImageMetricSettings>,
        G: AsRef<[u8]>,
    {
        let settings = settings.borrow().clone();
        let golden = golden.as_ref();
        let metrics = compare(&settings, golden, golden)?;
        Ok(Self {
            golden: GoldenImage {
                name: "golden".to_string(),
                width: settings.width,
                height: settings.height,
                pixels: golden.to_vec(),
            },
            settings,
            actual: golden.to_vec(),
            metrics,
            tick: 0,
        })
    }

    pub fn settings(&self) -> &ImageMetricSettings { &self.settings }
    pub fn metrics(&self) -> &ImageMetrics { &self.metrics }

    /// Compares one frame, advances the tick and returns the report.
    pub fn step(&mut self, actual: &[u8]) -> Result<Value> {
        let metrics = compare(&self.settings, &self.golden.pixels, actual)?;
        self.actual = actual.to_vec();
        self.metrics = metrics;
        self.tick += 1;
        Ok(self.report())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "settings": self.settings.to_json(),
            "golden": self.golden.to_json(),
            "actual": self.actual,
            "metrics": self.metrics.to_json(),
            "tick": self.tick,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self> {
        let schema = value.get("schema").and_then(Value::as_u64).unwrap_or(1);
        if schema != 1 {
            return Err(KeystoneError::invalid("unsupported visual regression schema"));
        }
        let settings = ImageMetricSettings::from_json(
            value.get("settings").ok_or_else(|| KeystoneError::invalid("settings required"))?,
        )?;
        let golden = GoldenImage::from_json(
            value.get("golden").ok_or_else(|| KeystoneError::invalid("golden image required"))?,
        )?;
        if golden.width != settings.width || golden.height != settings.height {
            return Err(KeystoneError::invalid("golden image dimensions differ from settings"));
        }
        let actual = decode_pixels(value.get("actual"))?;
        if actual.len() != frame_len(settings.width, settings.height)? {
            return Err(KeystoneError::invalid("actual frame has wrong pixel count"));
        }
        let metrics = ImageMetrics::from_json(
            value.get("metrics").ok_or_else(|| KeystoneError::invalid("metrics required"))?,
        )?;
        let tick = value.get("tick").and_then(Value::as_u64).unwrap_or(0);
        Ok(Self { settings, golden, actual, metrics, tick })
    }

    pub fn report(&self) -> Value {
        json!({
            "schema": 1,
            "tick": self.tick,
            "mae": self.metrics.mae,
            "psnr": self.metrics.psnr,
            "ssim": self.metrics.ssim,
            "pass": self.metrics.pass,
            "width": self.settings.width,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> ImageMetricSettings {
        ImageMetricSettings::new(8, 8, 255.0, 0.01, 0.03, 0.01, 30.0, 0.95, 120.0).unwrap()
    }

    #[test]
    fn compare_rejects_bad_length() {
        let settings = settings();
        let frame = vec![128u8; 8 * 8 * 3];
        assert!(compare(&settings, &frame[..frame.len() - 1], &frame).is_err());
        assert!(compare(&settings, &frame, &frame[..frame.len() - 1]).is_err());
        assert!(compare(&settings, &frame, &frame).is_ok());
    }

    #[test]
    fn identical_frames_have_ceiling_psnr() {
        let settings = settings();
        let frame = vec![128u8; 8 * 8 * 3];
        let metrics = compare(&settings, &frame, &frame).unwrap();
        assert_eq!(metrics.mae, 0.0);
        assert_eq!(metrics.mse, 0.0);
        assert_eq!(metrics.psnr, 120.0);
        assert_eq!(metrics.ssim, 1.0);
        assert!(metrics.pass);
    }
}
