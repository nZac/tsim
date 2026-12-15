//! A minimal software canvas for 2D UI: a `u32` pixel buffer in 0xAARRGGBB with the
//! few drawing primitives the game needs. Drawn colours are given as 0xRRGGBB and
//! made opaque; `clear(0)` gives a fully transparent canvas to overlay on the 3D view.

use crate::font;

const OPAQUE: u32 = 0xFF00_0000;

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.pixels.clear();
        self.pixels.resize(width * height, 0);
    }

    /// Fills everything; `0` is transparent, anything else becomes opaque.
    pub fn clear(&mut self, color: u32) {
        self.pixels
            .fill(if color == 0 { 0 } else { color | OPAQUE });
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let color = color | OPAQUE;
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = ((x + w).max(0) as usize).min(self.width);
        let y1 = ((y + h).max(0) as usize).min(self.height);
        if x0 >= x1 {
            return;
        }
        for row in y0..y1 {
            self.pixels[row * self.width + x0..row * self.width + x1].fill(color);
        }
    }

    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: usize, color: u32) {
        let s = scale as i32;
        let mut cx = x;
        for c in text.chars() {
            if let Some(rows) = font::glyph(c) {
                for (ry, row) in rows.iter().enumerate() {
                    for (rx, b) in row.bytes().enumerate() {
                        if b == b'1' {
                            self.fill_rect(cx + rx as i32 * s, y + ry as i32 * s, s, s, color);
                        }
                    }
                }
            }
            cx += font::ADVANCE as i32 * s;
        }
    }

    /// Text with a dark drop shadow, readable over any background.
    pub fn text_shadowed(&mut self, x: i32, y: i32, text: &str, scale: usize, color: u32) {
        let offset = scale as i32;
        self.text(x + offset, y + offset, text, scale, 0x05070B);
        self.text(x, y, text, scale, color);
    }

    pub fn text_centered(&mut self, cx: i32, y: i32, text: &str, scale: usize, color: u32) {
        let w = font::text_width(text, scale) as i32;
        self.text(cx - w / 2, y, text, scale, color);
    }
}

/// Multiplies each channel by `f` (0..1+) for simple shading.
pub fn shade(color: u32, f: f32) -> u32 {
    let ch = |shift: u32| (((color >> shift) & 0xFF) as f32 * f).clamp(0.0, 255.0) as u32;
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
