//! A minimal software canvas: a `u32` pixel buffer (0x00RRGGBB) with the few
//! drawing primitives the game needs.

use crate::font;

pub type Point = (f32, f32);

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

    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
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

    /// Fills a convex polygon using a scanline sweep.
    pub fn fill_convex(&mut self, pts: &[Point], color: u32) {
        if pts.len() < 3 || self.width == 0 || self.height == 0 {
            return;
        }
        let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        let y0 = (min_y.floor() as i32).max(0);
        let y1 = (max_y.ceil() as i32).min(self.height as i32 - 1);
        for y in y0..=y1 {
            let yc = y as f32 + 0.5;
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for i in 0..pts.len() {
                let (ax, ay) = pts[i];
                let (bx, by) = pts[(i + 1) % pts.len()];
                if (ay <= yc && by > yc) || (by <= yc && ay > yc) {
                    let x = ax + (yc - ay) / (by - ay) * (bx - ax);
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
            if lo > hi {
                continue;
            }
            let xs = (lo.round() as i32).max(0);
            let xe = (hi.round() as i32).min(self.width as i32);
            if xs < xe {
                let row = y as usize * self.width;
                self.pixels[row + xs as usize..row + xe as usize].fill(color);
            }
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
