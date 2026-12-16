//! Icons: Lucide SVGs (embedded, ISC license) rasterized with `resvg` at the size
//! the UI needs, then cached. Each icon becomes an 8-bit coverage mask that the
//! canvas tints with whatever colour it is drawn in.

use resvg::{tiny_skia, usvg};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Bug,
    Help,
    Pause,
    Pointer,
    Road,
    Bulldoze,
    Stop,
    Bus,
    Clock,
    List,
    Package,
    Track,
    Train,
    Signal,
}

impl Icon {
    fn svg(self) -> &'static str {
        match self {
            Icon::Bug => include_str!("../../assets/icons/bug.svg"),
            Icon::Help => include_str!("../../assets/icons/circle-question-mark.svg"),
            Icon::Pause => include_str!("../../assets/icons/pause.svg"),
            Icon::Pointer => include_str!("../../assets/icons/mouse-pointer-2.svg"),
            Icon::Road => include_str!("../../assets/icons/route.svg"),
            Icon::Bulldoze => include_str!("../../assets/icons/shovel.svg"),
            Icon::Stop => include_str!("../../assets/icons/signpost.svg"),
            Icon::Bus => include_str!("../../assets/icons/bus.svg"),
            Icon::Clock => include_str!("../../assets/icons/clock.svg"),
            Icon::List => include_str!("../../assets/icons/list.svg"),
            Icon::Package => include_str!("../../assets/icons/package.svg"),
            Icon::Track => include_str!("../../assets/icons/train-track.svg"),
            Icon::Train => include_str!("../../assets/icons/train-front.svg"),
            Icon::Signal => include_str!("../../assets/icons/traffic-light.svg"),
        }
    }
}

/// A square coverage mask, `size` x `size`, row by row.
pub struct Mask {
    pub size: usize,
    pub coverage: Vec<u8>,
}

thread_local! {
    static CACHE: RefCell<HashMap<(Icon, usize), Rc<Mask>>> = RefCell::new(HashMap::new());
}

/// The icon rendered at `size` pixels square, rasterized on first use.
pub fn mask(icon: Icon, size: usize) -> Rc<Mask> {
    CACHE.with(|c| {
        c.borrow_mut()
            .entry((icon, size))
            .or_insert_with(|| Rc::new(render(icon, size)))
            .clone()
    })
}

fn render(icon: Icon, size: usize) -> Mask {
    // Lucide strokes with `currentColor`; any opaque colour works since only the
    // alpha channel is kept.
    let svg = icon.svg().replace("currentColor", "#000");
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .expect("embedded icon parses");
    let mut pixmap = tiny_skia::Pixmap::new(size as u32, size as u32).expect("non-zero icon size");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Mask {
        size,
        coverage: pixmap.pixels().iter().map(|p| p.alpha()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_render_and_are_cached() {
        for icon in [
            Icon::Bug,
            Icon::Help,
            Icon::Pause,
            Icon::Pointer,
            Icon::Road,
            Icon::Bulldoze,
            Icon::Stop,
            Icon::Bus,
            Icon::Clock,
            Icon::List,
            Icon::Package,
        ] {
            let m = mask(icon, 32);
            assert_eq!(m.coverage.len(), 32 * 32);
            let lit = m.coverage.iter().filter(|&&a| a > 0).count();
            assert!(lit > 40 && lit < 32 * 32 / 2, "{icon:?}: {lit} lit pixels");
            assert!(Rc::ptr_eq(&m, &mask(icon, 32)));
        }
    }
}
