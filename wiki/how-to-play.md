# How to Play

Version 2 ("Metal") generates a 3D world of land and sea from a seed. You choose
its size and how much of it is water, then fly around it, rotate and tilt the
camera, save, and come back later.

## Start

```
cargo run --release              # windowed
cargo run --release -- --fullscreen
cargo run --release -- --new-world   # skip the menus
cargo run --release -- --new-world --seed C0FFEE --size 1 --water 1
```

`--size` and `--water` take a step from 0 to 4 (see the tables below). `--seed`
is hex.

```
```

## Menus

Use **Up/Down** (or **W/S**) and **Enter**. **Esc** goes back.

- **New World**: opens the world options (below).
- **Load World**: lists saved worlds, newest first.
- **Toggle Fullscreen**
- **Quit**

## New world options

Move with Up/Down and change values with Left/Right.

| Option   | Choices                                                       |
|----------|---------------------------------------------------------------|
| Size     | S (64x64), M (128), L (256), XL (512), 2XL (1024) tiles       |
| Water    | 5 steps: 10%, 30%, 50%, 70%, 90% of the world is under water  |
| Seed     | Type hex digits (Backspace deletes), or Enter for a random one |

The same seed, size and water setting always produce exactly the same world, so
you can share a world by sharing those three values. The world's ID is separate:
every new world gets its own ID, so saves never overwrite each other.

## In a world

| Input                       | Action                    |
|-----------------------------|---------------------------|
| W A S D / arrow keys        | Move the camera           |
| Left-mouse drag             | Pan the camera            |
| R / F                       | Tilt the camera up / down |
| Q / E                       | Rotate the world 90°      |
| `+` / `-` / mouse wheel     | Zoom                      |
| F5                          | Save                      |
| F11                         | Toggle fullscreen         |
| Esc                         | Pause menu                |

Move the mouse over the world and the tile under it is outlined, with its
coordinates in the HUD: `TILE x, z`, whether it is land or water, and its
elevation above (or depth below) the sea level. Tile coordinates run from 0 at
the north-west corner to the world size minus 1. Water tiles are outlined on the
water surface.

The HUD also shows the world's ID, seed, size and water share, and the FPS
counter is in the top right.

The pause menu offers Resume, Save, Main Menu and Quit. Saving writes
`world-<ID>.sav`, overwriting the previous save of the same world.

## Where saves live

- Linux: `$XDG_DATA_HOME/sim` (default `~/.local/share/sim`)
- macOS: `~/Library/Application Support/sim`
- Override with the `SIM_SAVE_DIR` environment variable.
