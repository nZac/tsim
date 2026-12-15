# How to Play

Version 1 ("Fire") is a foundation: you can create a world, fly around it,
rotate the view, save, and come back later. The world is a flat checkered
plain with a yellow tower in the middle, four blue pillars and a red tile at the
origin corner. It is rendered in 3D, so you can rotate and tilt the camera.

## Start

```
cargo run --release              # windowed
cargo run --release -- --fullscreen
cargo run --release -- --new-world   # skip the menu
```

## Menus

Use **Up/Down** (or **W/S**) and **Enter**. **Esc** goes back.

- **New World**: generates a world with a fresh ID.
- **Load World**: lists saved worlds, newest first.
- **Toggle Fullscreen**
- **Quit**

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

The pause menu offers Resume, Save, Main Menu and Quit. Saving writes
`world-<ID>.sav`, overwriting the previous save of the same world.

## Where saves live

- Linux: `$XDG_DATA_HOME/sim` (default `~/.local/share/sim`)
- macOS: `~/Library/Application Support/sim`
- Override with the `SIM_SAVE_DIR` environment variable.
