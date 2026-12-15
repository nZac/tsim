//! Draws a world through a camera onto a canvas.

use crate::camera::{Camera, TILE_H};
use crate::gfx::{Canvas, Point, shade};
use crate::world::World;

pub const BACKGROUND: u32 = 0x0B0F1A;
const TILE_A: u32 = 0x3C6E47;
const TILE_B: u32 = 0x356340;
const MARKER: u32 = 0xC0392B;
const SPRITE: u32 = 0xE0B040;

pub fn draw_world(canvas: &mut Canvas, world: &World, cam: &Camera) {
    canvas.clear(BACKGROUND);
    let cx = canvas.width as f32 / 2.0;
    let cy = canvas.height as f32 / 2.0;
    let at = |wx: f32, wy: f32| -> Point {
        let (sx, sy) = cam.project(wx, wy);
        (cx + sx, cy + sy)
    };

    // Far tiles first (painter's algorithm).
    let n = world.size as i32;
    let mut order: Vec<(f32, i32, i32)> = (0..n)
        .flat_map(|y| (0..n).map(move |x| (x, y)))
        .map(|(x, y)| (cam.depth(x as f32 + 0.5, y as f32 + 0.5), x, y))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));

    let (w, h) = (canvas.width as f32, canvas.height as f32);
    let margin = 80.0 * cam.zoom;
    for (_, x, y) in order {
        let (fx, fy) = (x as f32, y as f32);
        let quad = [
            at(fx, fy),
            at(fx + 1.0, fy),
            at(fx + 1.0, fy + 1.0),
            at(fx, fy + 1.0),
        ];
        let on_screen = quad
            .iter()
            .any(|p| p.0 > -margin && p.0 < w + margin && p.1 > -margin && p.1 < h + margin);
        if !on_screen {
            continue;
        }
        let color = if x == 0 && y == 0 {
            MARKER
        } else if (x + y) % 2 == 0 {
            TILE_A
        } else {
            TILE_B
        };
        canvas.fill_convex(&quad, color);
    }

    draw_sprite(canvas, world, cam, &at);
}

/// The single v1 sprite: a small prism standing on the middle tile.
fn draw_sprite(canvas: &mut Canvas, world: &World, cam: &Camera, at: &dyn Fn(f32, f32) -> Point) {
    let c = (world.size / 2) as f32 + 0.5;
    let r = 0.3;
    let lift = TILE_H * 1.2 * cam.zoom;
    let base = [
        at(c - r, c - r),
        at(c + r, c - r),
        at(c + r, c + r),
        at(c - r, c + r),
    ];
    let top: Vec<Point> = base.iter().map(|p| (p.0, p.1 - lift)).collect();

    let mut sides: Vec<(f32, usize)> = (0..4)
        .map(|i| ((base[i].1 + base[(i + 1) % 4].1) / 2.0, i))
        .collect();
    sides.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i) in sides {
        let j = (i + 1) % 4;
        let quad = [base[i], base[j], top[j], top[i]];
        canvas.fill_convex(&quad, shade(SPRITE, 0.55 + 0.15 * i as f32));
    }
    canvas.fill_convex(&top, shade(SPRITE, 1.1));
}
