// 1:1 counterpart of Python keystone/ui/font.py
//! Deterministic bitmap-font metrics (no texture atlas needed in Rust).

use crate::error::{KeystoneError, Result};

pub const GLYPH_WIDTH: usize = 5;
pub const GLYPH_HEIGHT: usize = 7;
pub const TRACKING: usize = 1;

pub fn text_width(text: &str, scale: usize) -> Result<usize> {
    if scale == 0 { return Err(KeystoneError::invalid("font scale must be positive")); }
    let count = text.chars().count();
    if count == 0 { return Ok(0); }
    Ok(count * (GLYPH_WIDTH + TRACKING) * scale - TRACKING * scale)
}

pub fn line_height(scale: usize) -> Result<usize> {
    if scale == 0 { return Err(KeystoneError::invalid("font scale must be positive")); }
    Ok(GLYPH_HEIGHT * scale)
}

pub fn truncate_text(text: &str, width: usize, scale: usize) -> Result<String> {
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}");
        if text_width(&candidate, scale)? > width { break; }
        out.push(ch);
    }
    Ok(out)
}

pub fn wrap_text(text: &str, max_width: f64, scale: usize) -> Result<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if lines.is_empty() || text_width(&lines.last().unwrap().clone(), scale)? + text_width(word, scale)? > max_width as usize {
            lines.push(word.to_string());
        } else {
            let last = lines.last_mut().unwrap();
            last.push(' ');
            last.push_str(word);
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_metric_parity() {
        assert_eq!(text_width("hi", 2).unwrap(), 22);
        assert_eq!(line_height(2).unwrap(), 14);
        assert!(text_width("", 1).unwrap() == 0);
        assert!(text_width("a", 0).is_err());
        assert!(truncate_text("abcdef", 12, 1).unwrap().len() <= 3);
        assert_eq!(wrap_text("a b c", 12.0, 1).unwrap().len() >= 1, true);
    }
}
