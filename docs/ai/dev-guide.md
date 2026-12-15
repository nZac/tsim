# Developer Guide

A walk through the codebase in the order the data flows. Everything is
written from scratch; the only dependencies are `winit` (window and input),
`wgpu` (talk to the GPU), and `bytemuck`/`pollster` (small helpers).

## Setup

The toolchain is managed with [mise](https://mise.jdx.dev): `mise install`,
then `cargo run`, `cargo test`.

## Architecture

```
winit event ──> main.rs ──> game.rs ──UI──> gfx.rs Canvas ──┐
 (keys, mouse)   App       Game state                       ├─> gpu.rs ──> window
                              └──scene (World, Camera)──────┘   (wgpu)
```

Each frame the game draws its 2D UI (menus, HUD) into a CPU `Canvas` with a
transparent background, and exposes the 3D scene (world + camera). `gpu.rs`
draws the 3D scene, then alpha-blends the canvas over it.

| File          | Job                                                                |
|---------------|--------------------------------------------------------------------|
| `main.rs`     | Window, event loop, fullscreen, maps winit events to `game::Key`.  |
| `game.rs`     | Screens (main menu, load list, play, pause) and input. No windowing or GPU code, so it is unit-testable. |
| `camera.rs`   | Orbit camera: ground target, yaw, pitch, zoom; view-projection.    |
| `math.rs`     | Tiny Mat4/Vec3 helpers (perspective, look_at, mul).                |
| `world.rs`    | The world model (id, seed, size). Intentionally tiny in v1.        |
| `mesh.rs`     | Builds the 3D geometry (ground tiles, boxes) for a world.          |
| `gpu.rs`      | wgpu setup, scene pipeline (depth-tested), overlay pipeline.       |
| `shader.wgsl` / `overlay.wgsl` | Lit flat-colour shader; fullscreen overlay shader. |
| `gfx.rs`      | `Canvas`: ARGB pixel buffer, rect and text drawing for the UI.     |
| `font.rs`     | Built-in 5x7 bitmap font.                                          |
| `save.rs`     | `key=value` save files (version 2; reads version 1), atomic write. |

## Key ideas

**Orbit camera.** The camera looks at a ground point (X, Z; Y is up) from
`distance = BASE / zoom` at a given yaw and pitch. `Q`/`E` change a target yaw
in quarter turns and `Camera::update` eases toward it; `R`/`F` change pitch.

**Colour.** Colours are authored as plain sRGB bytes. The surface is rendered
through a non-sRGB view so the GPU does not encode them a second time.

**Headless testing.** `Game` takes keys and exposes state without a window, so
the menu → world → rotate → save → load flow is tested in `game.rs`. The
camera maths and mesh are tested without a GPU. `--new-world` skips the menu
for manual runs.

**Saves.** Plain text, versioned. Written to a temp file and renamed so a
crash cannot corrupt an existing save.

## Adding things

- **A new screen**: add a `Screen` variant in `game.rs`, handle it in
  `key_down` and `draw`.
- **A new save field**: bump `VERSION` in `save.rs` and handle the old one in
  `decode`.
- **Rendering new things**: add geometry in `mesh.rs`; UI goes through the
  `Canvas` primitives.

## CI and releases

`.github/workflows/ci.yml` runs tests and clippy on Linux, and on macOS runs
tests and `scripts/bundle-macos.sh`, which produces `Transportation Sim.app`
(ad-hoc signed) zipped as a build artifact.
