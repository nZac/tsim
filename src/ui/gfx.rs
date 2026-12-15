//! A minimal software canvas for 2D UI: a `u32` pixel buffer in 0xAARRGGBB with the
//! few drawing primitives the game needs. Drawn colours are given as 0xRRGGBB and
//! made opaque; `clear(0)` gives a fully transparent canvas to overlay on the 3D view.

use crate::ui::font;
use crate::ui::icons::{self, Icon};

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

    /// A translucent rectangle: `alpha` (0..=255) is stored in the pixels, so it
    /// only looks see-through over a canvas that is later blended onto the scene.
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32, alpha: u8) {
        let px = (color & 0x00FF_FFFF) | ((alpha as u32) << 24);
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = ((x + w).max(0) as usize).min(self.width);
        let y1 = ((y + h).max(0) as usize).min(self.height);
        if x0 >= x1 {
            return;
        }
        for row in y0..y1 {
            self.pixels[row * self.width + x0..row * self.width + x1].fill(px);
        }
    }

    /// A filled circle; `alpha` is stored like in `fill_rect_alpha`.
    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, color: u32, alpha: u8) {
        for dy in -r..=r {
            let half = ((r * r - dy * dy) as f32).sqrt().round() as i32;
            self.fill_rect_alpha(cx - half, cy + dy, half * 2 + 1, 1, color, alpha);
        }
    }

    /// Draws `text` with its capitals' top edge at `y`, anti-aliased.
    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: usize, color: u32) {
        self.text_f(x, y, text, scale as f32, color);
    }

    /// Like `text`, with a fractional scale.
    pub fn text_f(&mut self, x: i32, y: i32, text: &str, scale: f32, color: u32) {
        let baseline = y + font::cap_height(scale);
        let mut pen = x as f32;
        for c in text.chars() {
            let g = font::glyph(c, scale);
            let m = &g.metrics;
            let gx = pen.round() as i32 + m.xmin;
            let gy = baseline - m.ymin - m.height as i32;
            for row in 0..m.height {
                for col in 0..m.width {
                    let cov = g.coverage[row * m.width + col];
                    if cov > 0 {
                        self.blend(gx + col as i32, gy + row as i32, color, cov);
                    }
                }
            }
            pen += m.advance_width;
        }
    }

    /// Draws `icon` tinted `color`, `size` pixels square with its top-left at (`x`, `y`).
    pub fn icon(&mut self, x: i32, y: i32, icon: Icon, size: usize, color: u32) {
        let m = icons::mask(icon, size);
        for row in 0..m.size {
            for col in 0..m.size {
                let cov = m.coverage[row * m.size + col];
                if cov > 0 {
                    self.blend(x + col as i32, y + row as i32, color, cov);
                }
            }
        }
    }

    /// Draws one pixel of `color` with coverage `cov` (0..=255) over what is there.
    fn blend(&mut self, x: i32, y: i32, color: u32, cov: u8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let dst = &mut self.pixels[y as usize * self.width + x as usize];
        let sa = cov as f32 / 255.0;
        let da = (*dst >> 24) as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        let mix = |shift: u32| {
            let s = ((color >> shift) & 0xFF) as f32;
            let d = ((*dst >> shift) & 0xFF) as f32;
            ((s * sa + d * da * (1.0 - sa)) / out_a).round() as u32
        };
        *dst = ((out_a * 255.0).round() as u32) << 24 | mix(16) << 16 | mix(8) << 8 | mix(0);
    }

    /// Text with a dark drop shadow, readable over any background.
    pub fn text_shadowed(&mut self, x: i32, y: i32, text: &str, scale: usize, color: u32) {
        let offset = scale as i32;
        self.text(x + offset, y + offset, text, scale, 0x05070B);
        self.text(x, y, text, scale, color);
    }

    pub fn text_centered(&mut self, cx: i32, y: i32, text: &str, scale: usize, color: u32) {
        let w = font::text_width(text, scale as f32) as i32;
        self.text(cx - w / 2, y, text, scale, color);
    }
}

/// Multiplies each channel by `f` (0..1+) for simple shading.
pub fn shade(color: u32, f: f32) -> u32 {
    let ch = |shift: u32| (((color >> shift) & 0xFF) as f32 * f).clamp(0.0, 255.0) as u32;
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
