# Developer Guide

A walk through the codebase in the order the data flows. Everything is
written from scratch; the only dependencies are `winit` (window and input) and
`softbuffer` (hand a pixel buffer to the window).

## Setup

The toolchain is managed with [mise](https://mise.jdx.dev): `mise install`,
then `cargo run`, `cargo test`.

## Architecture

```
winit event ──> main.rs ──> game.rs ──> render.rs ──> gfx.rs ──> softbuffer
 (keys, mouse)   App       Game state    draw_world    Canvas      window
```

| File         | Job                                                                 |
|--------------|---------------------------------------------------------------------|
| `main.rs`    | Window, event loop, fullscreen, maps winit events to `game::Key`.   |
| `game.rs`    | Screens (main menu, load list, play, pause) and input handling. No windowing code, so it is unit-testable. |
| `camera.rs`  | Position, zoom, rotation, and the isometric projection.             |
| `world.rs`   | The world model (id, seed, size). Intentionally tiny in v1.         |
| `render.rs`  | Draws tiles far-to-near (painter's algorithm) and the sprite.       |
| `gfx.rs`     | `Canvas`: pixel buffer, rect, convex polygon fill, text.            |
| `font.rs`    | Built-in 5x7 bitmap font.                                           |
| `save.rs`    | `key=value` save files, atomic write, listing.                      |

## Key ideas

**Projection.** A world point is translated by the camera, rotated by the
camera angle, then projected: `sx = (rx - ry) * W/2`, `sy = (rx + ry) * H/2`.
Because rotation is applied before projection, the angle can be any value.
`Q`/`E` change a target in quarter turns and `Camera::update` eases toward it.

**Painter's algorithm.** Tiles are sorted by projected `sy` and drawn far to
near, so no depth buffer is needed.

**Headless testing.** `Game` takes keys and draws to a `Canvas`; the
integration-style test in `game.rs` runs the menu → world → rotate → save →
load flow without a window.

**Saves.** Plain text, versioned (`version=1`). Written to a temp file and
renamed so a crash cannot corrupt an existing save.

## Adding things

- **A new screen**: add a `Screen` variant in `game.rs`, handle it in
  `key_down` and `draw`.
- **A new save field**: bump `VERSION` in `save.rs` and handle the old one in
  `decode`.
- **Rendering new things**: draw in `render.rs` using `camera.project` and the
  `Canvas` primitives.

## CI and releases

`.github/workflows/ci.yml` runs tests and clippy on Linux, and on macOS runs
tests and `scripts/bundle-macos.sh`, which produces `Transportation Sim.app`
(ad-hoc signed) zipped as a build artifact.
