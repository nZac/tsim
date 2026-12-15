//! Text rasterizing: Noto Sans (embedded, SIL OFL) drawn with `fontdue`. Glyphs
//! are rasterized once per (character, size) and cached.
//!
//! Sizes are given as a `scale`: a scale of `s` gives capital letters about
//! `7 * s` pixels tall. Fractional scales are fine; sizes are rounded to half a pixel.

use fontdue::{Font, FontSettings, Metrics};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const FONT_DATA: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");

/// Font size in pixels per em for a UI scale (capitals are ~0.714 em tall).
const PX_PER_SCALE: f32 = 10.0;

/// A rasterized glyph: placement metrics plus an 8-bit coverage bitmap.
pub struct Glyph {
    pub metrics: Metrics,
    pub coverage: Vec<u8>,
}

struct Fonts {
    font: Font,
    cache: HashMap<(char, u32), Rc<Glyph>>,
}

thread_local! {
    static FONTS: RefCell<Fonts> = RefCell::new(Fonts {
        font: Font::from_bytes(FONT_DATA, FontSettings::default()).expect("embedded font parses"),
        cache: HashMap::new(),
    });
}

/// The cache key for a scale: its font size in half pixels.
fn size_key(scale: f32) -> u32 {
    ((scale * PX_PER_SCALE * 2.0).round() as u32).max(2)
}

/// The glyph for `c` at `scale`, rasterized on first use.
pub fn glyph(c: char, scale: f32) -> Rc<Glyph> {
    FONTS.with(|f| {
        let mut f = f.borrow_mut();
        let key = (c, size_key(scale));
        if let Some(g) = f.cache.get(&key) {
            return g.clone();
        }
        let (metrics, coverage) = f.font.rasterize(c, key.1 as f32 / 2.0);
        let g = Rc::new(Glyph { metrics, coverage });
        f.cache.insert(key, g.clone());
        g
    })
}

/// Distance from the top of capital letters down to the baseline, in pixels.
pub fn cap_height(scale: f32) -> i32 {
    glyph('H', scale).metrics.height as i32
}

/// Width in pixels of `text` at `scale`.
pub fn text_width(text: &str, scale: f32) -> usize {
    text.chars()
        .map(|c| glyph(c, scale).metrics.advance_width)
        .sum::<f32>()
        .ceil() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitals_are_about_seven_pixels_per_scale() {
        for s in [1.0, 1.5, 2.0, 3.0, 4.0] {
            let h = cap_height(s) as f32 / (7.0 * s);
            assert!((0.9..1.2).contains(&h), "scale {s}: ratio {h}");
        }
    }

    #[test]
    fn width_grows_with_text_and_scale() {
        assert!(text_width("AB", 2.0) > text_width("A", 2.0));
        assert!(text_width("A", 4.0) > text_width("A", 2.0));
        assert_eq!(text_width("", 2.0), 0);
    }
}
