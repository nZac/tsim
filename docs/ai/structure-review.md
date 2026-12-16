# Structure review (Wave 0.1)

Generated review of `3d` at `0e22ae7`, written for the Wave 0.2 refactor
agents. Line numbers refer to that commit. Sizes: **S** is under half a day
for an agent, **M** about a day, **L** more than that.

**Build status on `3d` as checked out:**
- `cargo build`: passes, with 1 warning (`Game::settings` is never used, `src/game/mod.rs:328`).
- `cargo test`: passes, 109 tests, 0 failed.
- `cargo clippy --all-targets -- -D warnings`: **fails** with 4 errors:
  - the dead `Game::settings` at `game/mod.rs:328`;
  - `large_enum_variant` on `Screen` at `game/mod.rs:226` (`Play(Session)` is much larger than the other variants);
  - `manual_clear` at `game/tests.rs:389` and `game/tests.rs:488` (`truncate(0)`).

  Every agent's merge checklist runs this command, so these errors block every track until they are fixed (item B1).

## 1. Summary

The sim core is in good shape. It is deterministic, every change goes through
`Command`, and it has no UI or GPU code. The problems are about readiness for
what comes next. Bus and truck behaviour is special-cased everywhere, and
trains would add a third copy:

- **Bus and truck are forked, not parametrised.**
  - `Vehicle.freight: Option<Cargo>` stands in for the vehicle kind.
  - Arriving at a stop is written twice: `vehicles.rs:340-426` and `freight.rs:153-220` are about 90% the same code.
  - Fares and freight pay share a copied lateness formula (`economy.rs:99-106`, `economy.rs:120-126`).
  - `match v.freight` or `StationKind::Bus/Truck` decides behaviour in about 25 places across sim, game and render.
- **Pathfinding is written twice:** `vehicles::find_path` (`vehicles.rs:81-123`) and `Sim::plan_road` (`planner.rs:19-69`) are the same A* loop. Neither can serve rail, whose search nodes are (tile, direction), not tiles.
- **Prices and distances are bare constants in tile units.**
  - `economy.rs` mixes prices with tunables such as capacity, speed, catchment and opinion.
  - Fares use Manhattan *tile* distance.
  - Speed is `BUS_SPEED` tiles per tick.
  - Nothing knows how many metres a tile is.
  - The finer grid also breaks old saves: `save.rs` rebuilds the world from `size_step`, so changing `SIZES` makes `sim.size != world.size` (`save.rs:117`).
- **The save format has hidden traps.** `Ledger` holds `[Money; 5]` and `Station.cargo` holds `[u32; 4]`, so adding a `Category` (fines, freight income) or a `Cargo` makes every old save fail to load, even with `#[serde(default)]`.
- **The UI is enum-and-match, not registry.**
  - Adding one tool means editing six `match` arms in `tools.rs`.
  - `ui.rs` (1004 lines) and `window.rs` (963 lines) each hold five or more unrelated panels.
  - `ui_state()` (`game/mod.rs:622-715`) is a hand-maintained hash. A new panel that forgets to add its fields silently stops redrawing.
  - The apply, popup and status pattern is copied 6 times.
- **Render has fixed slots.** `gpu.rs` has exactly one `decals` and one `solids` buffer, rebuilt in full whenever `sim.version` changes. `structures.rs` holds every model. Vehicle meshes are built in `game/mod.rs:505-529`, not in render.

**The fix:**
- **A** adds a handful of sim seams: `Prices`, `Scale`, generic `astar`, `VehicleKind`, per-subsystem command handlers, tile occupancy and save-tolerant arrays. A keeps the `Command` JSON and the old names compiling.
- **B** turns tools, panels, windows and inspectors into one file each with one registration line.
- **C** turns models and mesh layers into one file each with one registration line, and moves vehicle meshes into render.

## 2. Cut list

### A `refactor-sim` (src/sim/**, src/save.rs, src/agent.rs, world.rs scale)

**A1 MUST (M): `Prices` table.** Needed by economy, rail-core and cities.
- **Problem:**
  - Prices are about 20 `pub const`s in `sim/economy.rs` (lines 7-118). They are read directly in `command.rs` (via `use economy::*`), `vehicles.rs:225,305,417,433`, `freight.rs:211`, `mod.rs:220`, `rival.rs:75,90,140`, `agent.rs:362-391`, `game/tools.rs:6` and `game/window.rs:11`.
  - Inflation cannot be applied to constants.
  - Non-price tunables live in the same file: `BUS_CAPACITY`, `BUS_SPEED`, `BUS_DWELL`, `CATCHMENT` and `OPINION_*`.
- **Change:**
  - Add `pub struct Prices` to `economy.rs`, holding base 1950 values in whole dollars and fare and freight rates in cents.
  - Add `pub inflation_bp: u32` (basis points, 10_000 = 1.0; an integer, for determinism).
  - Add `Sim.prices: Prices` with `#[serde(default)]`.
  - Lookups go through `Sim::price(&self, p: Price) -> Money`, where `enum Price { RoadTile, RoadSlope, RoadRemove, RoadUpkeep, Stop(StationKind), StopRemove, StopUpkeep, Vehicle(VehicleKind), Running(VehicleKind), HouseDemolish, HouseDemolishPerResident }`. Economy later grows the enum.
  - Fold the duplicated lateness code into one `Sim::delivery_pay(what: Carries, metres: u32, days: u64) -> Money`.
  - Move capacity, speed and dwell into `VehicleSpec` (A4). Leave the `OPINION_*` constants where they are, because cities will replace them.
  - Keep the old constants as `#[deprecated]` base values until B has switched over.

**A2 MUST (M): world scale and grid save key.** Needed by scale, economy, cities and all rail tracks.
- **Problem:**
  - Distances are raw tiles in many places:
    - `CATCHMENT` (`economy.rs:27`, used at `stations.rs:96,163`, `freight.rs:23,30,87,132` and `rival.rs:204`);
    - fare distance (`vehicles.rs:369`, `freight.rs:177`);
    - `BUS_SPEED` (`economy.rs:72`);
    - `FARE_TILES_PER_DAY`;
    - `LANE_OFFSET` (`vehicles.rs:16`);
    - rival `MAX_LINK` (`rival.rs:25`).
  - `save.rs` has no way to tell a legacy grid from a fine one. scale does not own `save.rs`, so this hook has to come from A.
- **Change:**
  - Add `pub struct Scale { pub metres_per_tile: f32 }` to `world.rs`, with `metres(tiles)`, `tiles(metres)` and `LEGACY` (pick a value for today's grid, and document it).
  - Add `World.scale` and `Sim.scale` (`#[serde(default = "Scale::legacy")]`), plus `Sim::distance_m(a: Tile, b: Tile) -> u32`, in integer metres for money maths.
  - Express catchment, fares, speeds and rival link range in metres, converted once.
  - In `save.rs`, write a new `grid=<metres_per_tile>` key. A missing key means legacy. `decode` passes it to `World::generate_with_id` / `World::flat`. This does not bump `VERSION`; a new key with a default is enough.
  - See §5.1 for the time-compression question that has to be settled first.

**A3 MUST (M): generic pathfinding and grid primitives.** Needed by rail-core and rail-signals; it also deletes a duplicate.
- **Change:**
  - New `sim/grid.rs` holding `Tile`, `Dir`, `step` and `l_path`, moved out of `roads.rs` (rail needs them without depending on roads). Re-export them from `roads` so the current `use crate::sim::roads::{Tile, Dir}` imports, about 15 files, keep compiling.
  - New `sim/path.rs`:
    - `pub trait Graph { type Node: Copy + Eq + Hash + Ord; fn edges(&self, n: Self::Node, out: &mut Vec<(Self::Node, u32)>); fn estimate(&self, n: Self::Node, goal: Self::Node) -> u32; }`
    - `pub fn astar<G: Graph>(g: &G, from, to, max_expanded: u32) -> Option<Vec<G::Node>>`
  - `find_path` and `plan_road` become small `Graph` impls: `RoadGraph<'a>(&'a Roads)` and `RoadPlanGraph { sim, world }`.
  - Scale the expansion cap with world area. The fixed `400_000` and `300_000` (`vehicles.rs:110`, `planner.rs:52`) will fail long routes on a 2048² grid.
  - Not in scope: a full `Network` container. Rail's track storage differs enough from roads that the shared piece is the search, not the storage.

**A4 MUST (M): `VehicleKind` and one stop-call path.** Needed by rail-trains, rail-stations and rail-ui; it also deletes duplicates.
- **Change:**
  - Add `#[serde(default)] Vehicle.kind: VehicleKind` with `enum VehicleKind { Bus, Truck }` (Train comes in Wave 2). `after_load` derives it from `freight` for old saves.
  - Add `VehicleKind::spec() -> &'static VehicleSpec { name: "BUS", plural, capacity, speed_mps, dwell_ticks, stop: StationKind }`.
  - Merge `arrive` and `arrive_truck` into one `Sim::call_at(i)`, keyed by `Carries { Passengers, Cargo(Cargo) }`. Keep `freight` as the saved field, with `Vehicle::carries()` as the accessor.
  - Use the kind in:
    - `spawn_vehicle` naming and capacity (`vehicles.rs:218-227`);
    - `vehicles_day` (`vehicles.rs:432`);
    - `fits_vehicles` (`command.rs:123-141`);
    - the `SellBus` price (`command.rs:274`);
    - the `BuyBus`/`BuyTruck` checks (`command.rs:250-271`), which become one `quote_buy(kind, cargo)`. Both JSON ops stay.
  - Stations: replace `kind == StationKind::Bus/Truck` gates (`stations.rs:165`, `freight.rs:85,114,194`, `stations.rs:52-55`) with capability methods: `StationKind::gathers_passengers()`, `gathers_cargo()`.
  - Route catchment checks through one `Sim::station_covers(&Station, Tile) -> bool`. Multi-tile platforms (rail-stations) then change one function, not five.
  - Plan for trains to live in the same `vehicles` list (see §5.6).

**A5 MUST (M): split `Command` handlers per subsystem.** Needed by rail-core and cities.
- **Problem:** `command.rs` puts every rule in two 150-line matches: `quote` at 165-315 and `apply` at 318-452. Each feature track would edit the same two functions.
- **Change:**
  - Keep the flat `#[serde(tag = "type")] enum Command`, its variants and its JSON exactly as they are. That JSON is the agent protocol (D4), and B/C/tests construct the variants directly.
  - Move each arm's body into its subsystem as `impl Sim` methods, with one line per arm left in the match:
    - `roads.rs`: `quote_build_road`, `apply_build_road`, `quote_remove_road`, and so on;
    - `stations.rs`;
    - `towns.rs` (demolish);
    - `vehicles.rs` (buy, sell);
    - `routes.rs` (create, edit, delete, set route).
  - Keep the shared prologue (company exists, not bankrupt) and epilogue (afford check, `book`, `changed`) in `command.rs`.
  - Put `category()` next to each handler, or keep it in the enum match.
  - A new subsystem then adds variants plus one line per match. That fits the plan's small-hooks rule.

**A6 MUST (S): save-tolerant arrays and a golden save fixture.** Needed by economy, cities and rail-stations.
- **Problem:** `Ledger.this_year` and `Ledger.last_year` are `[Money; 5]` (`company.rs:49-50`), and `Station.cargo` is `[u32; 4]` (`stations.rs:46`). A new `Category` (fines, freight income, loans) or `Cargo` (mail, goods tiers) breaks loading of every existing save.
- **Change:**
  - Add a `serde(deserialize_with = "pad")` helper that reads a shorter array and zero-fills the rest. Or switch to `Vec<Money>` indexed by `Category as usize`, with accessors.
  - Add `src/sim/testdata/v5_save.sav`, a small save written by today's build with a bus, a truck, a route and news. Add a test that decodes it and steps the sim for a month.
  - Every track's `cargo test` then shows that old saves still load. Today only synthetic v1-v3 headers are tested (`save.rs:168-256`).

**A7 MUST (S): tile occupancy query.** Needed by rail-core and cities.
- **Problem:** "Can I build here" is assembled by hand in each place:
  - `road_tile_cost` (`command.rs:144-162`: house, industry, water, slope);
  - `towns::buildable` (`towns.rs:69`);
  - `growth::free_for_house` (`growth.rs:115`);
  - `industry_site_ok` (`industry.rs:256`).

  Rail track and city zones add more layers. Without one query, towns will build houses on track and track will cut through houses.
- **Change:** add `Sim::tile_use(t) -> TileUse { road: bool, house: Option<usize>, industry: Option<usize>, station: Option<StationId> }`, a struct and not an exclusive enum, because trams share road tiles. Route the four callers through it. rail-core adds a `rail` field.

**A8 NICE (S): per-layer versions.** Needed by C, scale and cities.
- **Problem:** `Sim::changed()` (`mod.rs:158`) bumps one global counter, and `gpu.rs:688-695` then rebuilds every road, house and stop mesh. On a 4x-tile 2XL map with cities, that happens on every command and every monthly growth.
- **Change:** add `Sim::versions: Versions { roads, buildings, stations }` with `#[serde(skip)]`, plus `Sim::changed_layer(Layer)`. Keep `version` as their maximum, so current users still work.

**A9 NICE (S): `save.rs` imports `render::camera::Camera`.** Affects scale.
- **Problem:** `save.rs:3,95-111` reaches into the render module's zoom and pitch limits. The scale track will change those in `camera.rs`.
- **Change:** have `decode` return a plain `CameraState { x, y, zoom, rot, pitch }` and let `game` clamp it into a `Camera`. This removes a cross-track import.

**A10 NICE (S): passenger gathering cost.**
- **Problem:** `station_day` loops over every house for every station (`stations.rs:160-170`). On the finer grid with cities this grows as houses × stations.
- **Change:** iterate the catchment through `house_grid`.

**A11 NICE (S): split income in the ledger.**
- **Problem:** freight income is booked as `Category::Income`, which is labelled "PASSENGER INCOME" (`company.rs:37`).
- **Change:** after A6, split it into passenger and freight income.

Agent protocol (`agent.rs`, `headless.rs`, `agent_server.rs`) does not block anything. A must:
- keep the `Command` JSON;
- switch `agent::prices()` (`agent.rs:362-391`) to read `sim.price(..)`, keeping the same keys (D4);
- keep `agent.rs`'s one test passing.

### B `refactor-game` (src/game/**, src/ui/**, src/main.rs)

**B1 MUST (S): get `cargo clippy --all-targets -- -D warnings` passing on `3d`.**
- **Change:** delete or use `Game::settings` (`mod.rs:328`), box `Screen::Play(Box<Session>)` (`mod.rs:226`), and use `.clear()` at `tests.rs:389,488`.
- Merge this first, ahead of everything else, because every track's checklist runs clippy.

**B2 MUST (M): tool registry.** Needed by rail-core (`game/tools/rail.rs` is already named in the plan) and cities.
- **Problem:** `Tool` and `Group` are enums with matches in `name`, `icon`, `hint`, `group` (`tools.rs:70-117`), `compute_preview` (`tools.rs:258-435`) and `tool_release` (`tools.rs:602-666`).
- **Change:**
  - Make `game/tools/` a directory.
  - `mod.rs` holds `ToolState`, `Preview`, `price_line`, the tints, and `pub(super) static TOOLS: &[ToolDef]`, where `ToolDef { tool, group, name, icon, hint, preview: fn(&Session, Tile) -> Option<Preview>, press: Option<fn(&mut Session, Tile)>, release: fn(&mut Session, Tile) -> Option<String> }`.
  - One file per tool: `inspect.rs`, `road.rs`, `stop.rs`, `truck_stop.rs`, `bus_route.rs`, `bulldoze.rs`.
  - Keep `Tool` as a plain id enum, because tests use `Tool::Road`.
  - Add `ghost: Option<MeshBuf>` to `Preview` and pass it to `Frame.ghost`. That field exists (`render/mod.rs:28`) but is always `None` (`game/mod.rs:499`). Rail needs it to show ghost track.
  - Per-tool state such as the road anchor and the route draft stays in `ToolState` (it already does), so the plain functions avoid borrow problems.

**B3 MUST (M): split `ui.rs` into panels; panels own their redraw key.** Needed by rail-ui, cities and economy (the finance panel).
- **New files:**
  - `game/layout.rs`: `Layout`, the colour constants, `panel`, `menu` (`ui.rs:29-233`, `ui.rs:988-1004`);
  - `game/menus.rs`: draw code for the main, load, new-world and settings screens (`ui.rs:235-379`) and their key handling (`input.rs:6-190`);
  - `game/hud.rs`: top bar, toolbar, cursor tip, corner buttons and help (`ui.rs:383-664`);
  - `game/labels.rs`: town, industry and stop labels and popups (`ui.rs:665-803`);
  - `game/panels/finance.rs` (`ui.rs:804-931`);
  - `game/panels/debug.rs` (`ui.rs:932-987`);
  - news: `game/news.rs` is already separate.
- Group the panel booleans on `Session` (`mod.rs:115-136`) into `panels: Panels`.
- Replace the hand-built `ui_state` hash (`mod.rs:622-715`) with per-panel `fn redraw_key(&self, s: &Session, h: &mut impl Hasher)` calls from the same list that draws them, so a new panel cannot forget to add its key.

**B4 MUST (M): split `window.rs`.** Needed by rail-ui and economy.
- **New files:**
  - `game/windows/mod.rs`: `Window`, `WindowKind`, `Sheet`, `Click`, `cell` helpers (`window.rs:19-356`, `window.rs:881-940`);
  - `windows/assets.rs` (`window.rs:380-541`);
  - `windows/timetable.rs` (`window.rs:542-880`).
- `Sheet` is the best widget in the codebase, with layout and hit-testing together. Make it the shared panel body, so new windows (train buy flow, town authority) are a file plus a `WindowKind` entry.

**B5 MUST (S): inspector registry, one player-action helper, kind-agnostic labels.** Needed by rail-ui and cities.
- **Inspector:** split `inspector()` (`inspector.rs:56-252`) and `do_action` (`inspector.rs:255-328`) into `game/inspect/{mod,town,station,vehicle,industry}.rs`, each with `fn rows(s, id) -> Inspector` and `fn act(s, id, Action)`.
- **Action helper:** add one `Session::act_player(cmd, at: Option<Tile>) -> Result<Money, Refusal>`. It applies the command, adds the money popup and returns the refusal text. It replaces the copies at:
  - `tools.rs:559` and `tools.rs:580`;
  - `inspector.rs:278` and `inspector.rs:317`;
  - `window.rs:841`, `window.rs:858` and `window.rs:871`.
- **Labels:** once A4 lands, replace the `match v.freight` / `StationKind` string forks with `kind.spec().name` and the `StationKind` methods:
  - `inspector.rs:119-181`, `inspector.rs:210` and `inspector.rs:269`;
  - `window.rs:458`, `window.rs:490`, `window.rs:688-712`, `window.rs:772` and `window.rs:940-946`;
  - `ui.rs:758`;
  - `tools.rs:541`.

**B6 NICE (S):** replace `Settings::frac(2..5)` magic indices (`game/mod.rs:496-497`, `ui.rs:58-59,385,436`) with named accessors. This needs `settings.rs`, which no track owns (see §5.2).

**B7 NICE (S):** the `main.rs` dev flags are fine. Leave them alone.

### C `refactor-render` (src/render/**)

**C1 MUST (M): model and layer registry.** Needed by rail-core (`render/rail.rs`), cities (city building meshes) and rail-trains.
- **New files:**
  - `render/models/mod.rs`: `MeshBuf`, `cuboid`, `wall`, `quad_ao`, `drape`, `oriented_box` (`structures.rs:1-130`, `structures.rs:438-474`);
  - `models/road.rs` (`structures.rs:131-216`);
  - `models/stop.rs` (`structures.rs:220-291`);
  - `models/house.rs` (`structures.rs:292-421`);
  - `models/bus.rs` and `models/truck.rs` (`structures.rs:475-626`);
  - `models/industry.rs`, moved from `render/industry.rs`.
- New `render/layers.rs` with `pub static LAYERS: &[Layer]`, where `Layer { pass: Pass::{Decal, Solid}, build: fn(&World, &Sim, &mut MeshBuf) }`. It replaces the hard-coded `build_decals` and `build_solids` (`structures.rs:182,422`).
- Keep `render::structures::MeshBuf` as a re-export until B has rebased.

**C2 MUST (S): one place for world-to-render units.** Needed by scale.
- **Problem:** render units are tiles, which is fine to keep. But model sizes are bare tile fractions everywhere, including house heights (`structures.rs:307,355`) and vehicle dimensions. Camera and fog distances are tile counts (`camera.rs:11`, `look.rs:32-45`).
- **Change:**
  - Add `render/units.rs`: `pub fn m(scale: Scale, metres: f32) -> f32` (render units are tiles).
  - Re-author vehicles and buildings in metres through it. Per-tile pieces such as road width stay as tile fractions, since they should shrink with the tile.
  - Label the look and camera constants as tile units, so scale can retune them in one file.

**C3 MUST (S): build vehicle meshes in render.** Needed by rail-trains (consists).
- **Change:**
  - Move `Game::vehicle_mesh` (`game/mod.rs:505-529`) to `render/models/vehicles.rs::build(world, sim, alpha, selected) -> MeshBuf`, dispatching on `VehicleKind`.
  - `Frame` loses `dynamic` and gains `alpha: f32` and `selected_vehicle: Option<VehicleId>`.
  - C adds a 5-line hook in `game/mod.rs::frame()` (B's file).
- Without this, trains' consist rendering would land in `game/`.

**C4 MUST (S): GPU buffers per layer, rebuilt per layer.** Needed by rail-core, cities and scale.
- **Change:** replace the fixed `decals` and `solids` `DynMesh` fields (`gpu.rs:156-166`, rebuilt at `gpu.rs:688-695`) with `Vec<DynMesh>`, one per `LAYERS` entry. Rebuild each layer only when its version changes (A8; until A8 lands, use `sim.version`).
- Adding rail then touches no `gpu.rs` code.

**C5 NICE (M):** split `gpu.rs` (1107 lines):
- `gpu/mod.rs`: `Gpu`, `render`;
- `gpu/setup.rs`: device, layouts, pipelines (`gpu.rs:180-606`);
- `gpu/targets.rs`: MSAA, depth, overlay (`gpu.rs:1013-1107`);
- `gpu/capture.rs`: screenshot (`gpu.rs:941-1012`).

  No Wave 1 track needs this once C4 is in, so it can wait.

**C6 NICE (L, later):** chunked structure meshes, like the terrain, so one road edit on a 2XL fine grid does not rebuild the whole map. Do this only if profiling after scale shows it is needed.

**MUST count: A 7, B 5, C 4.**

## 3. Cross-track contracts

So B and C can start on day one, without waiting for A:

**A0, a contract commit.** A lands a small types-only commit on `3d` before B and C branch (S, about 2 hours). It contains:
- `crate::sim::grid::{Tile, Dir, step, l_path}`, re-exported from `crate::sim::roads`;
- `crate::world::Scale { metres_per_tile }`, `Scale::LEGACY`, `Scale::metres`, `Scale::tiles`, `World::scale(&self) -> Scale`;
- `crate::sim::vehicles::{VehicleKind, VehicleSpec}`, `VehicleKind::spec()`, `Vehicle::kind()` (derived from `freight` for now), `Vehicle::carries() -> Carries`;
- `crate::sim::stations::StationKind::{gathers_passengers, gathers_cargo}`;
- `crate::sim::economy::Price`, plus `Sim::price(&self, Price) -> Money` returning today's constants.

A then fills in the behaviour behind these on its branch.

**What B uses from A:**
- `Sim::price(Price::Vehicle(kind))`, in place of `BUS_PRICE` and `TRUCK_PRICE`;
- `VehicleKind::spec().name` and `.plural`;
- `Vehicle::carries()`;
- `StationKind` methods;
- `Sim::quote` and `Sim::apply` (unchanged);
- the `Command` variants (unchanged);
- `fmt_money` and `fmt_money_short` (unchanged);
- `economy::OPINION_LOW` (unchanged; cities owns it later).

**What C uses from A:**
- `World::scale()`;
- `VehicleKind`;
- `Vehicle::kind()`;
- `Sim::vehicle_pose` (unchanged);
- `Sim::version`, and `Sim::versions` / `Layer` if A8 lands.

**What B uses from C:**
- `render::Frame { alpha, selected_vehicle, ghost: Option<MeshBuf>, overlay, .. }`;
- `render::models::MeshBuf`, also re-exported at `render::structures::MeshBuf`.

**How A keeps old call sites compiling:**
- `pub use grid::*` in `roads.rs`;
- `#[deprecated]` economy constants that equal the base prices, removed in Wave 1 by economy;
- `vehicles::find_path(sim, a, b)` kept as a wrapper over `astar`;
- `Vehicle.freight` kept;
- `Sim::stops_kind` and `route_cargoes` kept;
- `Command` variants and JSON byte-for-byte the same. The existing JSON test at `vehicles.rs:684-700` and `agent.rs`'s test both guard this.

**Merge order:**
1. **B1** (clippy). Minutes.
2. **A0** (contract). B and C branch after this.
3. **A**, then **C**, then **B**. C's only hook in B's files is `frame()` in `game/mod.rs`. B is last because it has the most churn and is easiest to rebase onto a stable API. After C, B swaps deprecated constants for `Sim::price` and does the B5 label work.

## 4. Risks

- **`game/mod.rs` is the hot file.** B splits it. C hooks `frame()`. A's constant deprecations warn in `tools.rs` and `window.rs`, which matters because clippy runs with `-D warnings`. To keep that from breaking B mid-flight, A should add `#[allow(deprecated)]` at B's use sites, or delay the deprecation attribute until B has merged.
- **Old saves.**
  - `#[serde(default)]` does not cover fixed arrays (A6) or changes to world generation. `SIZES`, `WAVELENGTH` and `RELIEF` in `world.rs` are inputs to terrain regeneration, so changing any of them changes or breaks every existing save.
  - The scale track must gate new values behind the `grid=` key from A2 and keep legacy generation reachable.
  - The golden fixture (A6) is the tripwire.
- **`Sim::new` struct literal (`mod.rs:117-139`).** Every track that adds a `Sim` field edits the same literal, so parallel branches conflict. Have A give feature state its own `Default` sub-structs (for example `rail: RailState`), so a new field is one line in `Sim` plus `#[serde(default)]`.
- **Determinism.**
  - Inflation must be an integer index applied on a defined day (1 January) and stored in `Sim`.
  - Money from distances must use integer metres (`distance_m`), not `f32`.
  - `HashMap` is used only for lookups, never iterated in a way that affects state (checked: `planner.rs:32`, `vehicles.rs:90,361`, `freight.rs:169`). Keep it that way in `path.rs`. Tie-break the heap on `(f, g, node)` as today.
- **Tests that move with the seams.**
  - `game/tests.rs` asserts `ROAD_TILE` spending (`tests.rs:334-335`) and `Tool::*` ids. B2 and economy will touch these.
  - The sim tests hard-code tile coordinates on `World::flat(1, 77, 1)` and expect `BUS_PRICE` and `STATION`. Economy and scale must update them, not delete them.
  - `planner.rs:79` depends on the seed-42 town layout, which scale changes.
- **Performance after scale.** 4x tiles means:
  - A* caps are hit, and buses go `Lost` (A3);
  - full mesh rebuilds get slow (A8 and C4);
  - passenger gathering is O(houses × stations) (A10).

  None of these is a correctness problem, but they are the first things to check when scale merges.

## 5. Plan gaps and corrections

1. **Time compression is undefined, and it blocks A2 and economy.** One tick is one hour, and a bus covers 6 tiles a day. Real speeds, say 40 km/h, at any realistic metres-per-tile would cross the map in hours. "Metres per tile used for speeds" therefore needs a decision:
   - (a) a single `TIME_SCALE` that divides real speeds (TTD-style "vehicle time"); or
   - (b) unrealistic, gameplay-tuned speeds.

   Running cost per year and fare per kilometre only line up with option (a). The user should decide this before A2 starts.
2. **Unowned files.**
   - In Wave 0: `settings.rs`, `headless.rs`, `agent_server.rs`. Suggest assigning `settings.rs` to B, and the other two to A.
   - In Waves 1 and 2, the plan gives no owner for `sim/stations.rs`, `vehicles.rs`, `routes.rs`, `command.rs` or `mod.rs`, but rail-trains, rail-stations and rail-ui all need real edits there, not just hooks. Suggested owners:
     - rail-core: `command.rs` and `mod.rs`, for rail variants and fields;
     - rail-trains: `vehicles.rs`;
     - rail-stations: `stations.rs` and `freight.rs`;
     - rail-ui: `game/windows/timetable.rs` and `game/inspect/vehicle.rs`.
3. **Price and demolition overlap in Wave 1.** economy delivers "demolition priced by what is destroyed", and cities delivers "reaction to demolition". Make the split explicit: economy owns the cost formula in `Prices`; cities owns opinion and authority effects. Also decide who adds `Price` variants for track (rail-core) and fines (cities). Suggestion: each track adds its own variants as a hook, and economy only sets values.
4. **The scale track will break many tests and town layouts.** Its row should say it owns fixing coordinate-based tests across `sim/**`, and that it must keep legacy saves loading through `grid=`.
5. **Add to Wave 0:** the tile-occupancy query (A7) and the golden save fixture (A6). Neither is in the plan's seam list, and rail-core and cities both depend on them.
6. **Trains belong in the existing `vehicles` list,** as `VehicleKind::Train` with optional consist and rail-motion state behind `#[serde(default)]`, not in a separate list. Then these work for trains with no extra code:
   - routes;
   - timetable and assets windows;
   - inspector;
   - bankruptcy cleanup (`mod.rs:267-269`);
   - `served_stations` (`stations.rs:210`);
   - `vehicles_calling_at`;
   - opinion drift.

   A separate list would need a parallel path in each of these. State this in the rail-trains row.
7. **Trams (Wave 3) share road tiles.** `rail-core` should store track as its own per-tile layer, not exclusive with roads, and `TileUse` (A7) must allow road and tram track on the same tile. Note this in the rail-core row so the track storage does not need to be redone later.
8. **"Generic `Network`/graph" in the A row is broader than needed.** The part rail can share is the search (A3). Storage and edge rules differ: roads have 4 links per tile, track has directional pieces with diagonals and curves. Narrow the deliverable to `path::Graph` + `astar` so A does not over-build.
