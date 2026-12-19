# Developer Guide

A walk through the codebase in the order the data flows. Everything is
written from scratch; the only dependencies are `winit` (window and input),
`wgpu` (talk to the GPU), `fontdue` (font rasterizer), `resvg` (SVG icons), `serde`/`serde_json` (settings file), and `bytemuck`/`pollster` (small helpers).

## Setup

The toolchain is managed with [mise](https://mise.jdx.dev): `mise install`,
then `cargo run`, `cargo test`.

## Architecture

```
winit event ──> main.rs ──> game/    ──UI──> ui/gfx.rs Canvas ──┐
 (keys, mouse)   App       Game state                       ├─> render/gpu.rs ──> window
                              └──scene (World, Camera)──────┘   (wgpu)
```

Each frame the game draws its 2D UI (menus, HUD) into a CPU `Canvas` with a
transparent background, and exposes the 3D scene (world + camera). `gpu.rs`
draws the 3D scene, then alpha-blends the canvas over it.

| File          | Job                                                                |
|---------------|--------------------------------------------------------------------|
| `main.rs`     | Window, event loop, fullscreen, maps winit events to `game::Key`.  |
| `game/`       | Screens (main menu, load list, play, pause). No windowing or GPU code, so it is unit-testable. `mod.rs` state, update and `frame()`; `input.rs` keys and mouse; `layout.rs` `Layout`, colours, `panel`/`menu`; `menus.rs` the full-screen menus (drawing and keys); `hud.rs` top bar, toolbar, cursor tip, corner buttons; `labels.rs` labels over the world and money popups; `panels/` the panel registry (`PANELS`) plus finance (books, cash, price level), debug and help; `tests.rs`. |
| `render/camera.rs` | Orbit camera: ground target, yaw, pitch, zoom (a distance in metres, the same at any grid); view-projection; `basis` (the view's forward/right/up, for rays and the sky). |
| `render/math.rs` | Tiny Mat4/Vec3 helpers (perspective, orthographic, look_at, mul, frustum culling). |
| `render/look.rs` | The scene's look in one place: sun, ambient, exposure, sky, fog and shadow-map constants; builds the shaders' `Globals` uniform and the sun's shadow-map matrix. |
| `world.rs`    | World model and terrain generation: a `Terrain` of `Generated` (seeded fractal noise, exact water share via a sea-level quantile) or `Flat` (level ground, no water). |
| `render/mesh.rs` | Builds terrain in 32x32-tile chunks (colour from height, slope and noise; normals; baked ambient occlusion) plus a water grid per wet chunk that records depth. |
| `render/gpu.rs` | wgpu setup and the frame: shadow pass, then one 4x MSAA pass (sky, terrain, solids, decals, water, previews), then the UI overlay; culls chunks against the view and sun frusta. `--screenshot` capture. |
| `render/*.wgsl` | `shader.wgsl`: lighting, shadows, fog, sky, terrain facets, water; `overlay.wgsl`: the UI canvas. |
| `settings.rs` | Shareable `settings.json` (flat JSON object of percentages, forgiving to read; reads an old `settings.cfg` once); the field table drives the Settings page. |
| `ui/icons.rs` | Lucide SVGs (`assets/icons`, ISC) rasterized with `resvg` at the needed size, cached as tintable masks. |
| `ui/gfx.rs`   | `Canvas`: ARGB pixel buffer, rect and text drawing for the UI.     |
| `ui/font.rs`  | Text via `fontdue`: embedded Noto Sans (`assets/fonts`, SIL OFL), glyphs cached per size. |
| `save.rs`     | `key=value` save files (version 5; the sim is one `sim=<json>` line; `grid=` metres per tile), atomic write. The camera is a plain `CameraState`; `game/saved_camera.rs` clamps it into a render `Camera`. |
| `sim/`        | The game simulation, with no rendering or windowing: `mod.rs` (`Sim`, ticks, day/month/year ends, bankruptcy), `clock.rs` (speed and tick accumulator), `calendar.rs`, `economy.rs` (1950 base prices, the `Prices` table and inflation, `Sim::price`, `Sim::delivery_pay`, `Sim::resale`), `company.rs` (money and books), `command.rs` (the `Command` list and the shared quote/apply checks), `grid.rs` (`Tile`, `Dir`, `step`, `l_path`), `path.rs` (`Graph` trait and the one `astar`), `tile_use.rs` (what is on a tile), `roads.rs`, `towns.rs` (generation, zones and tiers, demolition), `growth.rs` (tiers, redevelopment, street grid), `authority.rs` (town councils), `stations.rs` (stops, rail station platforms, catchment, passengers), `freight.rs` (cargo at stops, deliveries), `vehicles.rs` (`VehicleKind`/`VehicleSpec`, driving, `call_at`), `routes.rs`, `report.rs` (`industry_report`: how a company serves each industry), `planner.rs` (road planning), `rail/` (track: `mod.rs` data and `Dir8` links, `build.rs` commands and costs, `graph.rs` the train search, `plan.rs` track lines and planning; see `docs/ai/rail.md`), `compat.rs` (save-tolerant arrays), `testdata/` (golden save), `rival.rs` (built-in AI), `news.rs`, `rng.rs`. |
| `agent.rs`    | The agent protocol: JSON requests (observe, map, quote, do, plan_road, wait...) handled against a `Sim` for one company. |
| `headless.rs`, `agent_server.rs` | `--headless` (stdin/stdout, time moves on `wait`) and `--agent-port` (TCP, served between frames by `game::AgentLink`). |
| `game/tools/`, `game/inspect/`, `game/windows/`, `game/news.rs` | Building tools, one file per tool (`TOOLS`); the inspector, one file per kind of selection; the Timetable, Assets and Industries windows, one file each (`WINDOWS`), built as `Sheet`s; the news ticker, panel and bankruptcy banner. |
| `render/models/` | One file per model: `road`, `rail` (track beds, sleepers and rails, and the build ghost), `stop`, `signal` (rail signals, drawn each frame), `house` (homes), `shop`, `office`, `works` (industry lots; shared plot helpers in `building.rs`), `industry`, `bus`, `truck`, `preview` (tile tints); `vehicles.rs` builds every vehicle each frame, picking the model by `VehicleKind`. `mod.rs` holds `MeshBuf` and shape helpers (`cuboid`, `wall`, `drape`, `oriented_box`). |
| `render/layers.rs` | `LAYERS`, the registry of static layers (one GPU buffer each, rebuilt when the layer's version changes). |
| `render/units.rs` | World-to-render units: `m(scale, metres)` turns metres into tiles with `World::scale()`. |
| `render/structures.rs` | Re-exports `MeshBuf` for code still on the old path. |

## Key ideas

**Orbit camera.** The camera looks at a ground point (X, Z; Y is up) from
`distance = BASE / zoom` at a given yaw and pitch. `Q`/`E` change a target yaw
in quarter turns and `Camera::update` eases toward it; `R`/`F` change pitch.

**Seeded worlds.** A generated world is a pure function of `(seed, size_step, water_step, scale)`; a flat world needs only `size_step` and `scale`. Saves record which with `terrain=` (version 4; older saves load as generated) and `grid=`.
`world::SIZES` are metres a side (S 768 m to 2XL 12 288 m); `tiles_per_side`
turns a step into tiles at a scale. New worlds use `Scale::NEW` (6 m tiles,
`World::generate_with_id`/`flat`); `generate_at`/`flat_at` take any scale,
and `Scale::LEGACY` (12 m) regenerates old saves bit for bit (a test pins it).
Heights live on tile corners, come from six octaves of value noise sampled in
metres (wavelength 1536 m), and are stretched to 0..240 m (`World::relief()`
in tiles), so the same seed is the same landscape at either scale. The sea level is the height quantile that
gives the requested water share, so 30% water means 30%. The noise is
hand-written (a hash plus smooth interpolation) rather than a crate so that a
seed keeps producing the same world across dependency updates. Saves store only
the three parameters and regenerate the terrain on load.

**Chunks and culling.** The world is cut into 32x32-tile chunks, each with its
own buffers and bounding box, built on all cores (`mesh::build_chunks`). Each
frame the six frustum planes are extracted from the view-projection matrix and
chunks outside them, or past the fog (`look::fog_end`), are skipped. Far
chunks draw at a coarser level of detail (`mesh::LOD_STRIDES`, chosen by
`lod_for` from the distance; shared index buffers from `lod_indices`), with
skirts hanging from each chunk's edges to hide cracks between levels; walls
follow the full-detail surface in each chunk's own index buffer. Water is a
flat quad per chunk that has any terrain below sea level, drawn after the
terrain with blending on and depth writes off so the seabed shows through.

**Side walls.** The terrain is a single sheet, so without help you could see
through the edge of the world from the side. Chunks on the world's border also
emit walls (`mesh::add_walls`): earth from the terrain down to a base height,
and an opaque water column wherever the edge dips below sea level. The water
part is cut where the terrain crosses sea level so it never overlaps the earth
wall. The walls are part of the chunk's opaque mesh and its bounding box.

**Mouse picking.** The cursor becomes a world-space ray (`Camera::ray`, the
inverse of the projection). `World::raycast` marches along it in steps that grow
with distance until it dips below the terrain or water surface, then bisects to
refine the hit; `tile_at` turns the hit into a tile. The ray is recomputed each
frame, since the camera moves under a still mouse. `mesh::build_highlight` makes
a faint fill and a ribbon outline that follow the terrain's heights, lifted and
widened in proportion to the camera distance so it stays visible at any zoom.

**Colour.** Colours are authored as `0xRRGGBB` sRGB, and `mesh::rgb` decodes
them to linear light, since lighting only adds up correctly in linear space.
The scene renders through an sRGB view of the surface so the GPU encodes the
result for the screen; the UI canvas is already sRGB bytes, so it renders
through a plain view of the same surface.

**Lighting.** `shader.wgsl`'s `light` adds a warm sun (dimmed by the shadow
map) to hemisphere ambient (cool sky above, warm bounce below, dimmed by
baked ambient occlusion), then an ACES curve tone-maps it. Distance fog
blends into the same `sky` function the background is drawn with, so the
world's edge fades into the horizon. Terrain is lit per triangle (normals
from screen-space derivatives) for a faceted look. Tune the values in
`render/look.rs`; `docs/ai/graphics-plan.md` explains each step.

**Shadows.** Each frame a depth-only pass renders terrain, buildings and
vehicles from the sun into a 2048x2048 map, through an orthographic box
around the look-at point that moves only in whole texels (so edges don't
shimmer). Scene shaders compare against it with 3x3 PCF. The SHADOWS setting
sets their strength; 0 skips the drawing.

**Headless testing.** `Game` takes keys and exposes state without a window, so
the menu → world → rotate → save → load flow is tested in `game/tests.rs`. The
camera maths and mesh are tested without a GPU. `--new-world` skips the menu
for manual runs.

**Saves.** Plain text, versioned. Written to a temp file and renamed so a
crash cannot corrupt an existing save.

## The simulation

**Ticks, not frames.** `Sim::step(&world)` advances one tick, which is one game
hour. `Clock::advance(dt)` turns real seconds into whole ticks at the current
speed (24 ticks a second at 1x, so a day a second), capped so a slow frame
can't snowball. Rendering interpolates buses between their last two tick
positions with `Clock::alpha`. The sim never reads the wall clock or the
frame rate, so the same commands on the same world give the same game.

**Every change is a `Command`.** The player's tools, the built-in rivals and
outside agents all go through `Sim::quote` (price or refusal, no change) and
`Sim::apply` (checks, charges, then changes). Previews in the UI are quotes.
A refusal carries a reason and often a tile. `command.rs` keeps the shared
checks (company exists and is solvent, can afford it, booking, the layer's
version bump); each command's rules are a `quote_*`/`apply_*` pair in its
subsystem (`roads.rs`, `stations.rs`, `towns.rs`, `vehicles.rs`,
`routes.rs`), called from one line in each match. The `Command` JSON is the
agent protocol: keep it stable.

**Units: metres and real speeds (decision D5).** `World::scale()` and
`Sim::scale` say how many metres a tile is (`Scale::NEW`, 6 m, for new
worlds; `Scale::LEGACY`, 12 m, for saves made before it; saved as `grid=`).
Sizes the sim places by area or distance (industry counts, footprints via
`IndustryKind::size_at` and `Industry::side`, spacing) are in metres too. Distances that matter are in metres and
converted once: catchment (`economy::CATCHMENT_M`, `Sim::catchment_reach`),
fares and freight (`Sim::distance_m`, integer metres, Manhattan between
stops), lane offset, rivals' link range. Vehicle speeds are real km/h in
`VehicleSpec::speed_kmh`; `tiles_per_tick(scale)` divides by
`world::TIME_SCALE` so trips take game days.

**Prices.** The constants in `economy.rs` are base values in 1950 US
dollars, per km for road (turned into per-tile prices with `Sim::scale`) and
per unit otherwise; `docs/ai/economy.md` has the table and sources.
Everything charged goes through `Sim::price(Price::..)`,
`Sim::demolish_cost(residents)`, `Sim::resale(&Vehicle)` (75% of today's new
price, 8 points less a year, at least 10%) and `Sim::delivery_pay(Carries,
metres, days)` (one formula for fares and freight; `Sim::rate_cents` gives
today's rates). Fares and freight are real 1950 per-km rates times
`economy::TRAFFIC_FACTOR` (`TIME_SCALE / 6`), so a vehicle's yearly takings
don't move when time compression is retuned. All of it applies
`Sim::prices.inflation_bp` (basis points, 10 000 = 1950; only the index is
saved), which grows each 1 January by the US CPI for the year just ended
(`economy::CPI_BP`, 3% after 2024). Money is nominal. Vehicle base prices
live in `VehicleSpec`.

**Vehicles by kind.** `Vehicle::kind` (`VehicleKind`, saved; old saves derive
it from `freight`) and `kind.spec()` give name, capacity, speed, dwell, price
and the stop kind it calls at. Every arrival goes through `Sim::call_at`,
keyed by `Vehicle::carries()`; stops answer with `StationKind::gathers_*`,
`Station::take` and `Sim::station_accepts`. Catchment tests go only through
`Sim::station_covers` / `station_reaches`. Trains will be another
`VehicleKind` in the same `vehicles` list.

**Route orders.** `Route::orders` holds a `StopOrder` per stop, by its place in
`stops` (`#[serde(default)]`, omitted from saves while all are off; read with
`Route::order(i)`, or `Sim::stop_order(v)` for the stop a vehicle is at, which
falls back to the default if the route changed under it). Editing a route
(`Route::restop`) keeps each stop's orders; removing a stop drops its own.
The one order so far is `wait_full` ("load until full", set by
`Command::SetWaitFull { route, stop, on }`): at the end of its dwell a vehicle
there goes to `State::Waiting` instead of leaving, boards each tick through
`Sim::board` (the same loading `call_at` does), and leaves once full, once
the order is off, or when `Sim::can_fill(v)` (checked daily) says nothing
more can come: for passengers, no house with people in the stop's
catchment; for cargo, no industry in reach that makes it (a smelter or
factory counts only with stock or output this month or last). The agent
protocol reports `Waiting` as `"loading"`. A new order is a field on
`StopOrder` (with `#[serde(default)]`) and its check in the vehicle tick.

**Moving vehicles.** `Command::SetRoute` is sent from the route picker: the
Assets window with `moving: Some(vehicle)` (`windows::pick_route`), opened by a
vehicle row's route button or the inspector's CHANGE ROUTE. It lists the
owner's routes whose stops fit the vehicle's kind.

**Paths.** A network implements `path::Graph` (nodes, edges with costs, an
estimate); `path::astar` searches it with a cap from `path::cap_for` (grows
with the world). Roads: `vehicles::RoadGraph` (`find_path`) and
`planner::RoadPlanGraph` (`plan_road`). Rail searches (tile, heading):
`rail::graph::TrackGraph` for trains, `Sim::plan_track` for new track.

**Occupancy.** `Sim::tile_use(t)` returns a `TileUse` with one field per
layer (road, house, industry, stop, rail, rail_station; not exclusive, so tram track can
share a road tile). `Sim::site_free` adds terrain and refuses track. Road
building, towns, growth and industry siting all ask it; a new layer adds a
field.

**Rail track.** `Sim::rail` stores, per tile, links in eight directions
(`Dir8`); pairs at least 135 degrees apart are the pieces trains run on
(straights and 45 degree curves), three or more links a switch or crossing.
Heavy rail meets roads only at straight, right-angle level crossings.
`Command::BuildTrack { path, kind }` / `RemoveTrack { tiles }`; prices
`Price::Rail*`; layer `Layer::Rail`. Design and Wave 2 hooks:
`docs/ai/rail.md`.

**Deterministic.** Randomness comes from the sim's own seeded `Rng`, which is
saved. Towns are generated from the world seed, so the same seed gives the same
towns.

**Rhythm.** Every tick buses move. Every day stops gather passengers and
ratings drift, buses pay running costs, rivals whose turn it is act. Every
month figures roll over, upkeep is charged, towns grow and solvency is
checked. Every year the books roll over and results make the news.

**Render invalidation.** `Sim::changed_layer(Layer)` bumps one of
`Sim::versions` (roads, buildings, stations, routes, rail); `Sim::version` is the
newest of them. Each entry of `render::layers::LAYERS` has its own GPU buffer
and a `version: fn(&Sim) -> u64` reading the sim layers it draws; `gpu.rs`
rebuilds a layer only when that value (or the world) changes. Vehicles are rebuilt
every frame from the sim (`models::vehicles::build`, using `Frame::alpha` and
`Frame::selected_vehicle`).

**Towns: zones and tiers.** A town's buildings are `Sim::houses` (`House`,
one per lot) with a `Zone` (homes, shops, offices, industry) and a tier
(`Zone::tiers()`: cottage, terrace, apartment block; shop, high street;
office, office tower; workshop, works) with a capacity per 12 m lot, scaled
by lot area (`Sim::lot_capacity`). Homes hold `population`, the rest `jobs`;
`House::people()` (both) makes and attracts passengers (`station_day`,
`catchment_population`). `Sim::town_stats(id)` counts a town up; its
`demand()` is jobs short of a share of residents per zone (offices only from
`OFFICE_TOWN` people) and homes always a little; `pick_zone` takes the most
wanted zone allowed at that distance (`zones_allowed`: core, middle,
outskirts). Monthly growth (`growth.rs`) fills buildings to capacity, then
raises tiers where `tier_needs` (centre, population, `Town::service`) are
met, redevelops central homes as shops/offices when wanted, builds new lots
on free tiles beside streets but never on the town's grid lines
(`Sim::on_street_grid`, kept for streets), and when full calls
`extend_streets`: one street up to a block long, dead end or grid branch,
nearest the centre first, only on tiles whose `TileUse` is entirely empty
(so company road, stops and any new layer such as rail are never touched),
joining only plain town streets. Freight helps growth up to
`TownStats::freight_wanted` (per resident and per shop job). Town radii and
block sizes are laid out in metres via `Scale`. Older saves load homes at
tier 0; `adopt_buildings` (in `after_load`) fits tiers to their residents.

**Town councils (`authority.rs`).** `Sim::authority` holds a rating 0..1000
(start 500) per town per company (`Sim::rating`), shown as an `Attitude`.
Every company, rivals included, is rated by the same rules: construction
noise (`Act::BuildRoad`/`BuildStop`/`BuildRail` points), demolition (points
by people, plus `Sim::demolition_fine` in the quote below `FINE_FREE`,
priced by `Price::DemolitionFine`), and monthly (`authority_month`) served
stops and riders up, stops unserved for `ABANDONED_DAYS` down, and a drift
back to neutral. Below `PERMIT_DEMOLISH` demolition is refused, below
`PERMIT_BUILD` all construction inside town limits (`Sim::town_at`);
crossing either line posts news. Builders call
`Sim::authority_check(company, tile, Permit::Build | Permit::Demolish) ->
Result<(), Refusal>` in their quote and `Sim::authority_record(company,
tile, Act)` after applying. Commands do this in one place:
`Sim::command_permit` (start of `quote`) and `Sim::command_acts` (taken
before `apply` changes anything, recorded after); a new command adds an arm
to each.

**Events and news.** `Sim::events` are transient (fare popups; drained by the
UI, not saved). `Sim::news` is the saved feed the ticker, panel and agents read.

**Dev flags** for screenshots and debugging: `--new-world [--seed --size
--water --flat --rivals]`, `--cmd '<json Command>'` and `--connect
X1,Z1,X2,Z2` (applied in order, as the player), `--days N` (runs the
clock N days, e.g. to see towns grow), `--town ID` (selects a town for the
inspector), `--look X,Z,ZOOM`,
`--follow BUS_ID`, `--press c,space,...`, `--list-towns`, and `--screenshot
PATH` (draws 30 frames, saves the last as a PNG and quits; compare rendering
changes with it).

## Adding things

- **A new setting**: add a `Field` to `FIELDS` and a matching struct field and
  `field`/`field_mut` arm in `settings.rs`. The Settings page and the file
  pick it up; add a named accessor next to the others (`Settings::text_scale` and friends) and read that.
- **A new screen**: add a `Screen` variant in `game/mod.rs`, a key handler and
  a draw arm in `game/menus.rs`, and its hash in `Game::ui_state`
  (`game/panels/mod.rs`).
- **A new tool** (rail track, signals): add a `Tool` id in
  `game/tools/mod.rs`, write `game/tools/<name>.rs` with `pub(super) const
  TOOL: ToolDef { tool, group, name, icon, hint, preview, press, release,
  enter, ghost }`, and add `<name>::TOOL` to `TOOLS` (its place there is its
  place in the group's menu). `preview(s, hover)` returns the tile tints and
  the cursor text, usually through `quote_line` so prices come from
  `Sim::quote`; `release(s, pressed, now)` acts through
  `Session::act_player(cmd, at)`, which applies the command and floats the cost
  up from `at`. Per-tool drafts (road anchor, route so far) live in
  `ToolState`. `ghost(s, hover)` returns a `MeshBuf` for `Frame::ghost`. A new
  toolbar button is a `Group` id and a line in `GROUPS`; number keys follow
  that order.
- **A new panel** (anything drawn in-world): write a `PanelDef { draw,
  redraw_key, covers }` and add it to `PANELS` in `game/panels/mod.rs` at its
  place in the stack (bottom to top). `redraw_key` must hash everything the
  picture depends on: `Game::ui_state` walks the same list, so a panel can't
  be drawn without one. `covers` keeps clicks over it off the world. If it
  opens and closes, add a flag to `Panels`. Use `Ctx::preview` to skip it (or
  force it open) behind the settings page.
- **A new window** (train buy flow, town authority): a `WindowKind` id and a
  `Window` variant for its state in `game/windows/mod.rs`, a file
  `game/windows/<name>.rs` with a `WindowDef { kind, name, key, key_label,
  hint, icon, open, sheet, click }`, and a line in `WINDOWS`. Build the body as
  a `Sheet` (text, buttons, rows; drawing and hit-testing share it); add any
  new clickable thing to `Click` and handle it in the window's `click`.
- **A new kind of selection** for the inspector: a `Selection` variant, a file
  `game/inspect/<name>.rs` with `rows(s, id) -> Option<Inspector>` and, if it
  has buttons, `act(s, id, Action)`, and an arm each in `Session::inspector`
  and `Session::do_action`. Inspector buttons wrap onto lines of up to four. Label vehicles and stops through
  `VehicleKind::spec()` (`name`, `plural`), `Vehicle::carries()`,
  `StationKind::gathers_*` and `inspect::calls_at(stop_kind)`, not bus/truck
  matches.
- **A new save field**: in `Sim` and what it holds, add `#[serde(default)]` so
  older saves still load. New feature state goes in its own `Default`
  sub-struct (`#[serde(default)] pub rail: RailState`): `Sim` derives
  `Default`, so `Sim::new` needs no edit. Fixed arrays indexed by an enum that
  may grow (`Category`, `Cargo`) use `#[serde(deserialize_with =
  "compat::pad")]`. For the file format itself add a key with a default (like
  `grid=`) or bump `VERSION` in `save.rs` and handle the old one in `decode`.
  `save::golden` loads `sim/testdata/v5_save.sav` (written before Wave 0),
  runs a month and pins the money: never regenerate the fixture; update the
  pinned numbers only when a change means to alter prices or rules.
- **A new builder** (rail track, stations): in its quote call
  `Sim::authority_check(company, tile, Permit::Build)` for each new tile
  inside a town, and after applying `Sim::authority_record(company, tile,
  Act::BuildRail { tiles: 1 })` (or add an arm to `command_permit` /
  `command_acts` in `authority.rs` for a `Command` variant). Add a
  `TileUse` field for the new layer so towns never build streets or
  buildings over it.
- **A new action**: a `Command` variant (`sim/command.rs`), a line in its
  `quote`, `apply`, `category` and `layer` matches, a `quote_*`/`apply_*` pair
  in its subsystem, a tool or inspector button that sends it, and a line in
  `docs/ai/agent-protocol.md`.
- **A new price**: a base constant in 1950 dollars in `sim/economy.rs` (per
  km for anything linear, converted with `Sim::per_tile`), a field in `Prices`
  (`#[serde(skip)]`, set in `Default`) and a `Price` variant read in
  `Sim::price` (inflation is applied there); a line in `docs/ai/economy.md`;
  add it to `agent::prices`. Run `cargo test --release balance_report --
  --ignored --nocapture` to see rivals' money over eight years, and
  `first_line_report` for what a player's first line earns. A number that
  should change with difficulty goes in `sim/difficulty.rs`'s table, not at
  the call site.
- **A new vehicle kind**: a `VehicleKind` variant and its `VehicleSpec`;
  `call_at`, running costs, buying and selling follow from the spec.
- **A new static model** (rail track, city buildings): write
  `render/models/<name>.rs` with a `pub fn build(world: &World, sim: &Sim, buf:
  &mut MeshBuf)` that appends every instance, add `pub mod <name>;` in
  `models/mod.rs`, and add a `Layer { name, pass, version, build }` to
  `render/layers.rs`. `pass` is `Pass::Decal` for flat things on the ground
  (pulled forward in depth, no shadow) or `Pass::Solid` for standing things
  (lit, cast shadows); within a pass layers draw in list order. A model with
  both (industry: yard and buildings) registers two layers. `gpu.rs` needs no
  change.
- **A new vehicle model**: write `render/models/<name>.rs` with `pub fn
  model(buf: &mut MeshBuf, v: &Vehicle, p: &Pose)` and add its
  `VehicleKind` arm in `models::vehicles::model`. `Pose` gives the position,
  heading, ground height, company colour and `p.m(metres)` / `p.ahead(metres)`.
- **Units in models**: render units are tiles. Author real objects
  (buildings, vehicles, heights) in metres through `units::m(world.scale(),
  ..)` (or `Pose::m`). Things that must fit a tile are metres clamped to it:
  a road (`road::half_widths`) is 7 m with pavements on the 12 m grid and,
  on the 6 m grid, a 5.5 m carriageway (two 2.75 m lanes) between 0.25 m
  kerbs at the tile's edges; stops stand just off the asphalt, reaching up
  to 0.6 m into the plot beside. Industry models are laid out in legacy
  tiles and stretched over their footprint. The camera's zoom is metres
  (`BASE_DISTANCE_M / zoom`, `Camera::distance_m`; `distance()` is tiles);
  look distances (`look.rs`) and the water shader (`Globals::time.y` is
  metres per tile) are metres.
- **Previews**: tile tints go in `Frame::overlay`; other translucent
  geometry in `Frame::ghost`. Terrain geometry is in `render/mesh.rs`; UI goes
  through the `Canvas` primitives.
- **A new world setting**: add it to `World::generate_at`, the new-world
  screen in `game/`, and `save.rs` (bump `VERSION`, keep old saves loading).

## Crash reports

Code: `src/debug/` (`mod.rs` hook and API, `report.rs` format and files,
`upload.rs` consent and Sentry, `watchdog.rs` memory limit), `src/game/crash.rs`
(the launch dialog).

**Debug mode.** `--debug` or `SIM_DEBUG` set to any value (even `0`) turns it
on; `debug::install` reads both first thing in `main`. Every report has the
message, backtrace and the last 200 actions (`debug::note`). Debug mode adds a
full save taken before each command (`debug::snapshot`), which costs a save per
command. `debug::save_in` pulls that save back out of a report.

**Files.** Reports live in `crashes/` inside `save::dir()` (`SIM_SAVE_DIR`
overrides it):

- `crash-<unix secs>.txt` (`-1`, `-2` on a clash) is an unsent report.
- `crash-N.txt.sent` is a report that was uploaded (renamed on success).
- `crash-N.txt.shown` is an empty marker: the launch dialog showed that report.
- `consent` holds `ask`, `always` or `never`. Missing or unknown means `ask`.

At start-up `prune` keeps the newest 10 reports (sent or not) and drops any
older than 30 days, with their `.shown` markers and orphan markers.

**Format.** Header lines (version, OS, arch, debug on/off, `kind:`, `args:`),
then `=== ENV ===` (build SHA, os, arch, gpu, backend), then one of
`=== PANIC ===`, `=== GPU ERROR ===` or `=== OUT OF MEMORY ===`, then
`=== BACKTRACE ===`, `=== LAST ACTIONS (oldest first) ===`, `=== MEMORY ===`
(only for out-of-memory: rss, limit, gpu_buffer_bytes, entity counts) and
`=== SAVE (before the last command) ===` last (debug mode only). Old reports
without `kind:`, ENV or MEMORY still parse as panics. `Gpu::new` fills the GPU
fields through `debug::set_gpu`.

**Who writes one.** The panic hook (`debug::install`) writes a `Panic` report.
`debug::fatal(stage, err)` is for setup failures such as no adapter: it writes a
`GpuError` report and exits with code 1. The wgpu uncaptured-error handler
(`on_gpu_error` in `render/gpu.rs`) replaces wgpu's panicking default: the first
error calls `debug::report` (a `GpuError` report, game keeps running) and later
ones only go to the action log so a broken frame loop cannot fill the disk.

**Memory watchdog.** One thread samples the process footprint every second. At
4 GiB (`HARD_LIMIT`) it writes an `OutOfMemory` report and exits with code 3.
The report buffer (256 KiB) is reserved up front. The thread reads atomics that
the game publishes (`publish_counts`, `publish_gpu_buffer_bytes`) and never
touches the `Sim`. It is not started with `--headless` or `--screenshot`, so
agent and CI runs cannot exit with code 3. The footprint is `phys_footprint` on
macOS, which counts compressed and Metal-backed pages and can read higher than
Activity Monitor's Memory column; on Linux it is `VmRSS` from
`/proc/self/status`; elsewhere it reads 0 and the limit never fires.

**Consent and the dialog.** Consent is `Consent::{Ask, Always, Never}`. Settings
has a CRASH REPORTS row that steps through them and a DELETE CRASH DATA row
(press Enter twice) that removes every `crash-*` file but keeps `consent` and
all saves. At launch (`crash::launch`):

- `ask`: the newest unsent report that has no `.shown` marker opens the CRASH
  REPORT screen, and `mark_shown` runs at once, so each report is offered once.
  Choices are SEND (only if `can_send`), NOT NOW, NEVER ASK (sets `never`) and
  DISCARD (deletes the file); a failed send adds RETRY. NOT NOW leaves the file
  on disk until it is sent, deleted or pruned.
- `always` and the build can send: the newest unsent report is uploaded in the
  background with no dialog, and the game shows a status line with the result.
- `never`: nothing is offered or sent. Reports are still written.

**Sentry.** `SENTRY_DSN` is read at compile time (`option_env!`); a build
without it (or with an empty one) has `can_send() == false`, the dialog says the
report stays on this computer, and nothing is ever uploaded. Upload happens only
from the dialog or the `always` path, never in the panic hook, because a crash
must not wait on the network. `client_options` builds a private client (no
global Sentry state) with `release` = the build SHA (`SIM_BUILD_SHA`, from
`GITHUB_SHA` in CI or `git describe` locally, set by `build.rs`), `environment`
= compile-time `SENTRY_ENVIRONMENT` (default `dev`), `send_default_pii = false`,
and default integrations off. The event carries the exception type and message,
parsed frames, tags (`kind`, os, arch, gpu, backend), the memory breakdown as
context, and the report text as `crash-report.txt`. The home directory is
replaced with `~` in what is sent. A `--debug` report includes the save, so
that goes too.

**CI.** `[profile.release]` keeps line tables (`debug = "line-tables-only"`,
`split-debuginfo = "packed"`, `strip = "none"`) and `panic = "unwind"`; the hook
needs both. The macOS job passes `SENTRY_DSN` and `SENTRY_ENVIRONMENT`
(`production` on a tag, else `dev`) to `bundle-macos.sh`, which copies
`sim.dSYM` to `dist/`. When `SENTRY_AUTH_TOKEN`, `SENTRY_ORG` and
`SENTRY_PROJECT` are all set, a step uploads the dSYM with `sentry-cli` under
release `$GITHUB_SHA` (it is `continue-on-error`). Missing secrets skip the
upload, and a missing `SENTRY_DSN` gives a local-only build. The Linux job does
not set `SENTRY_DSN`, so Linux builds keep reports local.

## CI and releases

`.github/workflows/ci.yml` runs tests and clippy on Linux, and on macOS runs
tests and `scripts/bundle-macos.sh`, which produces `Transportation Sim.app`
(ad-hoc signed) zipped as a build artifact.
