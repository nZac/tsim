# Graphics plan: lighting, atmosphere, shadows, water

A generated plan to make the game look good without touching the simulation.
Each numbered step is one commit, so the work can be reviewed in order. Steps
1–4 make up the first pass, the "lighting pass". Steps 5–8 follow it.

## Where we are

- One shader (`src/render/shader.wgsl`). Lighting is one fixed directional
  light: `color * (0.45 + 0.55 * diffuse)`. No specular, shadows, fog or
  ambient occlusion.
- No anti-aliasing: `sample_count: 1` on every pipeline in `src/render/gpu.rs`.
- Colours are sRGB bytes passed straight through a non-sRGB surface view
  (`config.format.remove_srgb_suffix()`). Lighting maths therefore runs on
  gamma-encoded values, which makes shading look muddy and flattens contrast.
- The sky is a flat clear colour (`SKY`, almost black).
- Terrain colour depends only on height (`terrain_color` in
  `src/render/mesh.rs`). Smooth normals and smooth colour interpolation give a
  banded, plastic look.
- Water is one flat quad per chunk: a single blue at alpha 0.55 (`fs_water`).
- `Globals` holds only `view_proj`, so the shaders don't know the camera
  position, the sun or the time.

## Art direction

Go for **stylised low-poly**, in the spirit of Mini Motorways and Townscaper.
It fits the procedural geometry that already exists, needs no textures or
asset pipeline, and holds up at every zoom level. Rules:

- A small, saturated palette, chosen on purpose. Warm sun, cool shadows.
- Terrain and buildings read as facets, not smooth plastic.
- Depth comes from atmosphere (fog, sky) and grounding (shadows, AO), not from
  detail.

This replaces the master plan's iso-overworld sprite pack. That pack is a 2D
isometric tileset and doesn't fit the 3D renderer.

## Steps

### Lighting pass

1. **4x MSAA.** Create a multisampled colour target (4 samples, the surface
   format) alongside the depth texture, and give the depth texture 4 samples
   too. Set `multisample.count = 4` on every 3D pipeline (terrain, water,
   decals, solids, ghost, highlight fill and line). Resolve into the surface
   texture at the end of the 3D pass. The UI overlay pass stays single-sample
   and draws over the resolved image. Recreate the MSAA target in `resize`.
   Fall back to 1 sample if the adapter doesn't support 4 for the format.

2. **Linear colour pipeline.**
   - Render the 3D scene to the sRGB view of the surface, so the GPU encodes
     on output. Keep a non-sRGB view (both go in `config.view_formats`) for
     the overlay pass, so the CPU canvas, already sRGB bytes, isn't encoded
     twice.
   - Convert colours to linear in `mesh::rgb` (one place, exact sRGB→linear
     curve). Fix the tests that compare against `rgb(...)` values.
   - Grow `Globals` to hold `view_proj`, `camera_pos`, `sun_dir`, `sun_color`,
     `sky_color`, `ground_color`, `fog_color`, `fog_start` / `fog_end` and
     `time`, keeping 16-byte alignment. Fill it in each frame in `gpu.rs`.
   - Lighting: a warm sun (about `1.0, 0.95, 0.85`) for diffuse, plus
     hemisphere ambient, `mix(ground_color, sky_color, n.y * 0.5 + 0.5)`.
     The sun comes in low from one side, roughly 35° elevation, so relief
     shows.
   - Simple tone mapping (ACES fitted or Reinhard on luminance) before output,
     so the brighter lighting doesn't clip.
   - Retune the palettes in `terrain_color`, `structures.rs` (houses, roofs,
     roads, buses) and the water by eye after the switch. Everything will look
     washed out until then.

3. **Sky and distance fog.**
   - Replace the flat clear colour with a fullscreen sky pass drawn first: a
     vertical gradient from the horizon colour to the zenith colour, computed
     from the view ray (pass the inverse `view_proj`), with a soft glow around
     the sun.
   - Exponential fog in every 3D fragment shader, based on distance from
     `camera_pos`, blending towards the horizon colour. Scale fog density
     with camera distance (zoom), so close-ups stay clear and wide shots get
     depth.
   - The world's side walls and edge then fade into the horizon instead of
     ending sharply.

4. **Terrain colour variation and facets.**
   - Per-vertex colour noise: a low-frequency hash of `(x, z)` from the
     world's own noise (deterministic, no new crate) nudges hue and lightness
     a few percent. That breaks up the bands.
   - Slope term: steeper corners blend from grass to dirt to rock, using
     `normal.y`.
   - A shoreline strip of sand that follows height above sea level and slope,
     not a fixed height band only.
   - Faceted shading: compute normals per face in the fragment shader
     (`normalize(cross(dpdx(pos), dpdy(pos)))`, passing world position
     through), so terrain looks low-poly. Keep the smooth vertex normals for
     the side walls. If it looks too harsh, use a 50/50 mix of face and smooth
     normals.

Check the result after step 4 against before-and-after screenshots (see
"Checking the work").

### Grounding and water

5. **Sun shadow map.**
   - A depth-only pass from the sun with an orthographic projection fitted to
     the visible ground area around the camera target. A 2048² `Depth32Float`
     texture, texel-snapped so shadows don't swim when the camera moves.
   - All opaque geometry (terrain chunks, solids, buses) is drawn into it.
     Decals and translucent geometry are not.
   - Sample it in the lit fragment shaders with a comparison sampler and 3×3
     PCF, plus a slope-scaled depth bias. Shadows only darken the sun term,
     never the ambient.
   - A setting to turn shadows off (in `settings.rs`, see "A new setting" in
     the dev guide).

6. **Water.**
   - A dedicated water vertex format, or reuse `Vertex` with world position
     passed through. Animate normals from two or three scrolling sine/noise
     waves driven by `Globals.time`.
   - Fresnel: blend from a deep colour looking down to the sky colour at
     grazing angles. A sun highlight (Blinn-Phong, high exponent).
   - Depth-based colour and foam: bake water depth (sea level minus seabed
     height) into the water mesh. The water quad becomes a grid at chunk
     resolution with depth per vertex. Shallow water is lighter and more
     transparent, and a thin animated foam band sits where depth is near
     zero.
   - Keep it translucent and depth-tested, as it is now.

7. **Baked ambient occlusion.**
   - Terrain: darken each corner by how much the neighbouring heights rise
     above it (a cheap horizon test over 8 directions, 2–3 tiles out). This is
     computed in `build_chunk`.
   - Buildings: darken the bottom of walls and the ground decal ring around
     each house and shelter, using vertex colours in `structures.rs`.
   - Multiply AO into the ambient term only.

8. **Post-processing polish.** Render the 3D pass to an offscreen HDR target
   (`Rgba16Float`), then a final pass does:
   - tone mapping (moved here from step 2) and a slight colour grade;
   - a soft vignette;
   - optional tilt-shift, a depth-based blur of the top and bottom of the
     screen for a model-railway look, behind a setting.

   With an HDR target, MSAA resolves into the HDR texture, not the surface.

## Later ideas, not planned

- Edge outlines on buildings and roads (depth and normal edge detection in the
  post pass).
- A day–night cycle tied to the sim clock: sun direction and palette by hour,
  with lit windows at night.
- Trees and props scattered from the world seed with instanced meshes.
- Clouds casting moving shadows (a scrolling noise texture over the shadow
  term).

## Checking the work

- Before step 1, take reference screenshots with the dev flags, for example
  `cargo run -- --new-world --seed 7 --rivals 2 --look X,Z,ZOOM` at three
  zooms (close street, town, whole map), then the same with `--flat`. Retake
  them after each step and compare.
- Keep the existing mesh tests passing. Add tests for anything CPU-side:
  sRGB→linear conversion, terrain colour noise is deterministic and within
  bounds, AO stays in `[0, 1]` and is 1 on flat ground, and the shadow
  projection contains the visible ground.
- Watch the frame rate (the FPS indicator) on the largest world size,
  especially for MSAA (step 1), shadows (step 5) and post-processing (step 8).
- Update the rendering sections of `docs/ai/dev-guide.md` (the `render/` rows
  and "Colour") as each step lands.
