# Rail track (Wave 1 `rail-core`)

Generated design notes for the track layer: what is stored, which pieces
exist, how trains will search it, and where signals, platforms and trams
attach in Wave 2 and 3. Code: `src/sim/rail/` (data, commands, graph,
planner), `src/render/models/rail.rs`, `src/game/tools/rail.rs`.

## Data model

Track is its own per-tile layer, `Sim::rail: RailState`, beside roads rather
than instead of them. It is sparse (a `BTreeMap<Tile, TrackTile>`, so walking
it is deterministic) and saved behind `#[serde(default)]` as
`{"tracks": [[x, z, links, owner, kind], ...]}`. Older saves have no `rail`
key and load with no track.

```rust
pub struct TrackTile {
    pub links: u8,          // one bit per Dir8
    pub owner: CompanyId,   // one owner per tile
    pub kind: TrackKind,    // Heavy | Tram | Monorail
}
```

- **Links, not pieces.** A tile stores which of eight directions (`Dir8`: N,
  NE, E, SE, S, SW, W, NW) it has track towards. A link is a half-track from
  the tile centre to a **port**: the middle of a side (N/E/S/W) or a corner
  (diagonals). A link always exists on both tiles it joins
  (`RailState::link`), so the network is consistent by construction.
- **Pieces are derived.** Two links on a tile make a piece a train can run
  along when they are at least 135 degrees apart (`joins`): straight across
  (4 kinds) or a gentle 45 degree curve (8 kinds); 12 pieces in all
  (`pieces`). A right angle in one tile is never a piece: a 90 degree turn
  takes two tiles (radius about 2.4 tiles).
- **Junctions** are tiles with three or more links: W, E and NE make a switch
  (W to E, W to NE). N, S, E and W make a diamond crossing (two straight
  pieces, no turning). Every link on a tile must join another unless it is
  the only one (`links_valid`); a single link is a dead end with a buffer
  stop at the centre.
- **Diagonals** run corner to corner through the centre. Two diagonals may not
  cross at a shared corner (`crossing_diagonal`): that would be a crossing no
  tile owns.
- **Ownership and kind** are per tile. A company can only add links on tiles
  it owns, so networks of different companies never join. Mixed kinds on one
  tile are refused.

`TileUse` gained `rail: Option<TrackKind>`. Towns, growth and industry
siting already avoid non-empty tiles; `Sim::site_free` also refuses track, so
town streets don't grow onto it.

## Roads and level crossings (decision)

Heavy rail shares a tile with a road only as a **level crossing**: exactly one
straight track (two opposite orthogonal links) at right angles to a road whose
links all lie on the other axis (straight or a dead end). Track may not end on
a road, turn on one, or run along one; roads may not join a crossing from the
side. Stops may not stand on a crossing, and track avoids stops.

- Track over road: checked on the finished links in `check_links`.
- Road over track: `Sim::road_over_track`, called from `quote_build_road`
  (hook in `roads.rs`). `road_tile_cost` refuses track tiles outright, so the
  road planner (`plan_road`), rivals and towns never create crossings; only an
  explicit `BuildRoad` path across the track does.
- Tram track shares any road tile (see "Trams"): the crossing rule is for
  `TrackKind::Heavy` only.

There are no bridges or tunnels yet; level crossings are the only way across a
road, and water blocks track.

## Slopes

Track hugs the terrain (no embankments). Two limits, both ratios so they
don't depend on metres per tile:

- `MAX_TILE_SLOPE` (0.75): the height difference across a tile's corners, as
  for roads (roads allow 3.0).
- `MAX_GRADE` (0.25): rise over run between the centres of two linked tiles.

Terrain heights are exaggerated, so these are far above real railway grades;
on the default generator about 75% of land links pass, so track follows
valleys and contours. Wave 2's slope speed limits can read `rail::grade`.

## Commands and costs

```json
{"type": "build_track", "path": [[10, 4], [11, 4], [12, 5]]}
{"type": "build_track", "path": [[10, 4], [11, 4]], "kind": "heavy"}
{"type": "remove_track", "tiles": [[11, 4]]}
```

- `BuildTrack { path, kind }`: tiles in order, each a neighbour of the last
  (diagonals count), turning at most 45 degrees per tile. Links already there
  are free. Cost: each new link is half its centre-to-centre length on each of
  its two tiles, at `Price::RailTrack` per kilometre, plus `Price::RailSlope` times
  the tile slope for each tile getting its first track. `kind` defaults to
  heavy; `monorail` is built (see "Monorail"); `tram` follows roads (see
  "Trams").
- `RemoveTrack { tiles }`: the company's own track on those tiles, at
  `Price::RailRemove` per tile. Neighbours lose the links to it; a neighbour
  left with no links loses its track.
- Refusals: outside the world, `WATER`, `TOO STEEP` (tile or grade),
  `BUILDING IN THE WAY`, `STOP IN THE WAY`, `OWNED BY <company>`, `TOO SHARP A
  TURN` (in the path, or leaving a tile's links invalid), `TRACK IN THE WAY`
  (crossing diagonals), `CROSS ROADS STRAIGHT, AT RIGHT ANGLES`,
  `TRACK TILES MUST BE NEIGHBOURS`, `TRACK NEEDS TWO TILES OR MORE`.
- Upkeep: `Price::RailUpkeep` per tile a year, charged monthly with roads.
- Prices are per km in 1950 dollars (`RAIL_*` in `economy.rs`, table in
  `docs/ai/economy.md`): $120,000/km to lay, $12,000/km to lift,
  $2,500/km/yr upkeep, slope extra 50% of a level tile per height unit.
- Town councils: new track tiles inside town limits need a build permit and
  lower the company's rating (`Act::BuildRail`); lifting track needs a
  demolition permit (`command_permit` / `command_acts` in `authority.rs`).
- Both commands bump `Layer::Rail` (`Sim::versions.rail`).

## Graph for trains (`rail::graph`)

`TrackGraph` implements `path::Graph` over `TrackNode = (Tile, Dir8)`: a
train at a tile's centre, heading `Dir8` (it came in on the opposite link).
Its edges are `RailState::exits(t, heading)`, the links that join the one
behind; each leads to the neighbour's centre with the link's direction as the
new heading. Cost is metres (via `Scale`) plus 2 m per curve, so straighter
routes win ties; the estimate is octile distance in metres.

- A train never reverses on open track: `(t, E)` and `(t, W)` are different
  nodes, which is what makes switches directional (from the branch a train
  can only head back onto the main line the way the curve points).
- `TrackGraph::route(from, to_tile)` finds the way to any heading on a tile
  (all arrivals fold into one goal node), as stations will want.
- `exits` doesn't require the link behind to exist, so a train can start at
  a dead end facing out. Reversing at dead ends and in stations is for Wave
  2 to add (an extra edge `(t, h) -> (t, h.opposite())` where allowed).

## Planning (`rail::plan`)

- `track_lines(a, b)`: the one or two octilinear lines from a to b (one
  diagonal run and one straight run, in either order). The tool uses the
  first that quotes.
- `Sim::plan_track(world, company, from, to)`: `astar` over `(tile, heading)`
  on open land (headings only change by 45 degrees per step), costing new
  track, slope and grade, following the company's own links cheaply, crossing
  roads only straight at right angles, and refusing others' track. Its result
  is a `BuildTrack` path; the quote has the final word. The tool falls back
  to it when neither line can be built; rivals and agents can use it later.

## Rendering

Two registry layers, both rebuilt on `versions.rail.max(versions.roads)`
(crossings depend on roads): **track beds** (decal: a shoulder and a ballast
ribbon) and **track** (solid: sleepers, two rails, red buffer stops at dead
ends). Each piece is a quadratic curve from one port through the centre to
the other, so neighbouring pieces meet at the port in line. Every vertex sits
on `World::mesh_height` plus a small lift, so track follows the terrain
facets. Sizes are metres via `units::m` (gauge 1.435 m; rails and sleepers a
little oversize to read at distance). On a level crossing only the rails
cross the roadway. `models::rail::ghost(world, sim, path)` draws planned
track for the tool's ghost.

## Signals (`rail::signals`, Wave 2 `rail-signals`)

Code: `src/sim/rail/signals.rs` (tests in `signals/tests.rs`). Stored in
`RailState::sig` (`SignalState`: signals plus held tiles, ordered maps, saved
behind `#[serde(default)]`, no key written when empty).

- **Signal**: key `TrackNode` `(tile, heading)`, the node a train has just
  after crossing it; it stands on the link behind (`heading.opposite()`) and
  needs a way on (`signal_site`). `SignalKind::Block` or `Path`. One-way: a
  signalled link may only be crossed in the signal's direction unless a
  second signal faces the other way.
- **Blocks**: tiles joined by links with no signal facing either way
  (`cut`). A junction tile is one tile, so always one block; with no signals
  the connected network is one block. `block_tiles(t)`, `blocks()` (ids by
  least tile).
- **Block signal** reserves the whole block beyond it; **path signal** only
  the path asked for (junction tiles whole), so trains can share a block.
- **Reservation** is a set of tiles held by one train (`TrainId = VehicleId`).
  Tile granularity makes overlap impossible in every case (bodies, reversal on
  a dead end, diamonds, opposing trains). All-or-nothing. It does not prevent
  deadlock: reserve far enough ahead to a place a train can wait.
- Removing track (`RailState::remove`) drops signals on it and on neighbours
  whose link behind went. Held tiles of removed track are the train's to
  release. Placing/removing signals while trains hold tiles can't create an
  overlap (the holds are tiles) but may leave a block partly held by two.

```rust
// RailState (src/sim/rail/signals.rs)
fn signal(&self, node: TrackNode) -> Option<SignalKind>;
fn signals(&self) -> impl Iterator<Item = (TrackNode, SignalKind)>;
fn signal_site(&self, node: TrackNode) -> bool;
fn cut(&self, t: Tile, d: Dir8) -> bool;
fn block_tiles(&self, t: Tile) -> Vec<Tile>;
fn blocks(&self) -> Blocks;                       // id_of(tile), tiles(id), count()
fn aspect(&self, node: TrackNode, train: Option<TrainId>) -> Aspect; // Red | Green
fn try_reserve(&mut self, train: TrainId, path: &[TrackNode]) -> Result<usize, ReserveError>;
fn try_reserve_with(&mut self, train: TrainId, path: &[TrackNode],
                    reverse_at: &dyn Fn(Tile) -> bool) -> Result<usize, ReserveError>;
fn needed(&self, path: &[TrackNode], reverse_at: &dyn Fn(Tile) -> bool)
    -> Result<BTreeSet<Tile>, ReserveError>;       // check only
fn release(&mut self, train: TrainId, tiles: &[Tile]);
fn release_all(&mut self, train: TrainId) -> usize;
fn held_by(&self, t: Tile) -> Option<TrainId>;
fn held_tiles(&self, train: TrainId) -> Vec<Tile>;
fn held(&self) -> impl Iterator<Item = (Tile, TrainId)>;
fn dead_end(&self, t: Tile) -> bool;
fn reversed(node: TrackNode) -> TrackNode;         // (t, h) -> (t, h.opposite())
// enum ReserveError { Empty, Disconnected{index}, AgainstSignal{index}, Held{tile, by} }
```

`path[0]` is the train's current node; later nodes are `exits` steps or a
reversal (`(t, h)` then `(t, h.opposite())`, allowed where `reverse_at(t)`;
`try_reserve` allows dead ends, stations pass their own rule). Crossing a
block signal at `path[i]`, `i > 0`, also takes its whole block. A train moves
only over tiles it holds, stops when the next step isn't held, and releases
tiles its tail has cleared. `TrackGraph` doesn't add the reversal edge itself:
trains add `RailState::reversed` at dead ends/terminals when routing.

Commands: `PlaceSignal { tile, heading, kind }` (re-placing the other kind
replaces it), `RemoveSignal { tile, heading }`; prices `Price::Signal(kind)`
and `Price::SignalRemove` ($1,500 block, $3,000 path, $300 to remove).
The signal tool and drawing are in "UI" below.

## Stations (Wave 2 `rail-stations`)

Code: `src/sim/stations.rs` (platforms, building, catchment, loading API),
`src/sim/freight.rs` (cargo reach), `src/render/models/platform.rs`,
`src/game/tools/rail_station.rs`.

A rail station is an ordinary `Station` (same `Sim::stations`, ids, ratings,
routes and `call_at` path) with `kind: StationKind::Rail`, which gathers and
takes **both** passengers and cargo, and `platforms: Vec<Platform>`
(`#[serde(default)]`, so old saves load). `Station::tile` is the middle tile
of the first platform (the anchor for distances and names).

```rust
pub struct Platform { pub start: Tile, pub dir: Dir8 /* E or S */, pub len: u32 }
pub struct PlatformSpec { pub from: Tile, pub to: Tile }        // in the command
pub struct PlatformStop { pub platform: usize, pub node: (Tile, Dir8), pub tiles: Vec<Tile> }
```

- **Platform rules.** A platform is a straight run of whole tiles (north-south
  or east-west) on the company's own heavy track where every tile is plain
  straight (`RailState::straight`: exactly two opposite links, so no switch,
  curve, dead end, diamond or diagonal) and has no road (never a level
  crossing). Length 2 tiles (at least 12 m) to 400 m; at most 8 platforms.
  A station is a set of **parallel** runs on lines at most 24 m apart that
  overlap along the line (`MAX_SPREAD_M`, `MAX_PLATFORM_M`, ...).
- **Commands.** `BuildRailStation { runs: [{from, to}, ...], station: null }`
  makes a station: `Price::Stop(Rail)` once plus `Price::RailPlatform` per
  tile (per-km base `RAIL_PLATFORM_PER_KM`, $400,000, so $2,400 a 6 m tile in
  1950; building $25,000). With `station: <id>` it adds platforms to that
  rail station (platform price only). `RemoveStation` removes a rail station
  too (`StopRemove` plus `Price::RailPlatformRemove` per tile), refused while
  vehicles call there. Council permits: a build permit at each run's first
  tile, and a `BuildStop` act (rating cost) for a new station.
  Refusals: `PLATFORMS RUN IN STRAIGHT LINES`, `PLATFORM TOO SHORT/LONG`,
  `PLATFORMS GO ON YOUR OWN TRACK`, `PLATFORMS NEED PLAIN STRAIGHT TRACK`,
  `NO STATIONS ON LEVEL CROSSINGS`, `ALREADY A STATION HERE`, `PLATFORMS
  MUST BE PARALLEL / TOO FAR APART / MUST OVERLAP ALONG THE LINE`, `TOO MANY
  PLATFORMS`, `NOT YOUR STATION`, `NOT A RAIL STATION`.
- **Locked tiles.** `TileUse::rail_station` says a platform stands on a tile
  (`Sim::rail_station_at`, `Sim::platform_at`). `check_links` refuses new
  links on a platform tile (`STATION IN THE WAY`: no branches, no turnouts),
  `quote_remove_track` refuses lifting a platform tile or any tile linked to
  one (`Sim::station_lock_near`), `road_over_track` refuses a road across a
  platform. Track beside a platform that adds no link to it is free as ever.
  Remove the station (bulldozer, or `RemoveStation`) to edit the track under it.
  Bankruptcy removes a company's stations, releasing the tiles.
- **Catchment.** `station_covers` and `station_reaches` (the only catchment
  tests) take the union of a square `catchment_reach()` (36 m) around every
  platform tile, so a long platform reaches along its whole length.
  `Sim::station_population(&Station)`, `Sim::platforms_population(&[Platform])`,
  `Sim::platforms_catchment(&[Platform])` (previews). `catchment_population`,
  `accepts_cargo` and `supplies_cargo` are by tile, but look up the station
  on that tile, so they give the whole station's answer.
- **Gathering and loading.** The daily passenger and cargo gathering in
  `station_day` / `hand_out_cargo` already work per station kind, so rail
  stations gather from houses and industry as soon as a vehicle's route
  includes them (rating, shares with other stops, patience, spoilage all as for
  bus and truck stops). A vehicle calling at one goes through `Sim::call_at`
  unchanged (it uses `Station::tile` for distance and `station_reaches` for
  delivery). For a train with passenger and freight wagons, which `call_at`'s one
  `carries()` can't express, use the entry points below.

### API for trains

```rust
// Where can a train of length_m metres stop? Each platform at least that long,
// in both directions. `node` is a TrackGraph node (front tile, heading) to
// route to; `tiles` are the tiles it covers, front first.
Sim::platform_stops(&self, id: StationId, length_m: f32) -> Vec<PlatformStop>
Sim::train_fits(&self, id: StationId, length_m: f32) -> bool
Sim::platform_at(&self, t: Tile) -> Option<(StationId, usize)>   // tile -> (station, platform index)
Sim::rail_station_at(&self, t: Tile) -> Option<&Station>
Platform::{tile(i), tiles(), end(), contains(t), headings(), stop_tile(heading)}
Station::{is_rail(), tiles(), platforms}

// Loading and unloading, per wagon kind (call once per carries()):
// takes up to `room` of `what` from the owner's station; counts boardings and
// marks it served. Returns how many. The caller records its own `Load`.
Sim::station_load(&mut self, id, owner: CompanyId, what: Carries, room: u32) -> u32
// `count` of `what` loaded at station `from` `days` ago arrive at `id`.
// If the station takes it: returns the pay (`delivery_pay`) and feeds the
// industry/depot; else 0 (keep the load). The caller books the income.
Sim::station_unload(&mut self, id, what: Carries, from: StationId, count: u32, days: u64) -> Money
```

Platform lengths are tiles, so metres via `Sim::scale` (a 6 m tile platform of
66 tiles takes a 396 m train). Whether a platform is occupied, and which end a
train enters, is the trains' business (signals' reservation); the station only
says where it may stop. Trains reverse only where the train code allows it
(`TrackGraph` has no reverse edge); `platform_stops` offers both headings.
Drawing: `models::platform` (a layer, slab, yellow edge and a canopy in the
owner's colour over the middle two thirds).

### Tool

`RAIL STATION` (rail group, `3 3`): drag along your own straight track; the
squares show who it serves. A run parallel to and near one of your stations
joins it (the title says `PLATFORM FOR <name>`); the bulldozer removes a
station by a click on any platform tile.

## Trains (Wave 2 `rail-trains`)

Code: `src/sim/rail/train.rs` (consist, motion maths, geometry, `TrainGraph`;
no `Sim`), `src/sim/rail/trains.rs` (buying, planning, reservations, stops, UI
view; tests in `trains/tests.rs`), `src/sim/vehicles.rs` and `routes.rs` (the
shared stop-call logic), `src/render/models/train.rs`.

A train is one `Vehicle` of kind `VehicleKind::Train` in `Sim::vehicles`, with
`Vehicle::train: Option<Box<Train>>` (`#[serde(default)]`, no save bump). It
shares ids, routes, orders (`wait_full`), `State` (`Loading`, `Waiting`,
`Driving`, `Lost`), profits and selling with buses and trucks. `Vehicle::pos`
and `heading` are the locomotive's nose; `passengers()` counts everything on
board and `capacity` is the whole consist.

- **Consist.** A locomotive plus 1 to `MAX_CARS` (12) cars, each
  `CarKind::Coach` (60 passengers, 20 m) or `CarKind::Wagon(Cargo)` (40 t,
  20 m); the locomotive is 18 m. Cargo is per car (`TrainCar::cargo`, `Load`s
  as for road vehicles). A train runs at its slowest part: locomotive 100 km/h,
  coach 110, wagon 80.
- **Buying: no depot.** `Command::BuyTrain { route, cars }` creates the train
  standing at the route's first station, on a free platform stop
  (`Sim::platform_stops` with the train's length plus a tile of slack, tiles
  nobody holds). Refusals: `A TRAIN TAKES 1 TO 12 CARS BEHIND ITS LOCOMOTIVE`,
  `TRAINS NEED RAIL STATIONS`, `NO TRACK FROM <a> TO <b>`, `NO PLATFORM AT <s>
  FITS THIS TRAIN` (every stop must), `NO FREE PLATFORM AT <s>`, `NO STOP ON
  THIS ROUTE BOTH GETS AND TAKES <cargo>` (a wagon's cargo). Cost
  `Sim::train_price(cars)`: `Price::Vehicle(Train)` (locomotive, $120,000 in
  1950) plus `Price::Car(CarClass::Coach | Wagon)` ($45,000, $6,000). Running:
  `Price::Running(Train)` ($40,000 a year) plus `Price::CarRunning` per car
  ($4,000, $800), charged daily like other vehicles (`Sim::running_cost`).
  Selling (`SellBus`) pays `resale` of `Sim::vehicle_value` (locomotive and
  cars) and lets the tiles go. `VehicleSpec::stop` is `Rail`, so route kinds
  match rail stations and `SetRoute`/`EditRoute` only accept rail routes
  every platform of which fits the train. `check_route` for rail stops asks
  `Sim::rail_connected(a, b)` (track from a stop of a to a platform of b, as
  it stands or turned round) instead of road paths.
- **Where it is.** `Train::trail` is a list of `TrackNode`s: the tiles the body
  covers, then the planned way to the stop. `head` is the nose in metres from
  `trail[0]`'s centre (links are centre to centre: one tile straight, 1.41
  diagonal); the body reaches back `length_m()`. `Train::point_at(scale, s)`
  turns a distance into a position and direction, following the quadratic
  pieces the track is drawn with (`piece_spine`, `train::piece_point`);
  `car_poses` places every car (each between two points on the trail, so cars
  bend round curves). `speed` is m/s.
- **Time.** A tick is one game hour, which `TIME_SCALE` squeezes into
  `DT_S` = 0.225 real seconds of motion, so real speeds and accelerations
  just work: `speed * DT_S` metres a tick (100 km/h is 6.25 m a tick, the same
  as `VehicleSpec::tiles_per_tick`). Acceleration 1.0 m/s^2, service braking
  1.2 m/s^2: a run has to be a few hundred metres to reach top speed (456 m
  of straight peaks at 80 km/h).
- **Speed limits** (`Train::speed_cap`): top speed; the braking curve
  `sqrt(2 * BRAKE * distance)` to the end of what is reserved (and to the stop);
  `CURVE_KMH` (45) through every 45 degree curve (`Dir8::turn` between the
  heading in and the link out), braked for ahead and held until the tail has
  cleared it; uphill, top speed falls by `CLIMB_LOSS` (2.0) per unit of grade
  (`rail::grade`, signed by the height difference) down to 20 km/h, again
  braked for ahead. Downhill is no faster.
- **Planning.** `Sim::train_depart` (from `depart`, so after the dwell or when
  lost) runs `astar` over `TrainGraph` (the `TrackGraph` rules plus: a link
  with a signal facing the other way can't be taken) from the last node of the
  trail to the `node` of each `platform_stops` entry of the next stop, picks the
  cheapest (a platform another train holds costs `OCCUPIED_M` more), and
  appends the path. **Reversal:** if the train stands exactly at the end of its
  trail (stopped at a platform) it may turn round on the spot, only on a
  platform tile or a dead end (`RailState::reversed`); the planner tries the
  turned-round train too and takes it if shorter than going on by more than
  `REVERSE_M` (60 m). The turned-round train's front is where its tail was
  (`Train::turned_round`). Reversal in mid-leg is not planned: a leg never
  turns back. No path: `State::Lost` for a day, then again (shown as `NoRoute`).
  Route and track changes under a train: `Train::check` on each change of
  `versions.rail`; a planned path that is gone is replanned, but track missing
  under the body or the reserved tiles **wrecks** the train (removed, news
  line, tiles released). Lifting track is refused with `TRAIN IN THE WAY` while
  any train holds the tile (`quote_remove_track`), so a wreck can only come from
  outside the commands.
- **Reservation and signals** (`reserve_ahead`). Tiles are reserved with
  `needed` / `try_reserve_with` from the tile the nose is in. The train asks for
  the whole path to its stop; if that fails it takes the longest prefix ending
  just before a signal (the only places it can wait for sure), stops at the exit
  port of the last reserved tile (`Train::limit`) and asks again every tick. It
  never lets go of reserved tiles ahead. As the tail passes an exit port the
  tile is `release`d unless the trail still uses it, plus blocks entered through
  block signals (`Train::blocks`) are held until no trail tile is in them. A
  path that crosses a signal the wrong way, or leaves the track, makes the
  train replan. A red aspect for display is `RailState::aspect`.
- **Deadlock avoidance, best effort.** Collisions are impossible (tiles are held
  by one train, checked in the tests by sampling every body against `held_by`).
  Deadlock is not: (1) a train will not take a prefix when track on its route is
  held by a train running the other way (`head_on`), so opposing trains do not
  enter the same single-track section from both ends; (2) the whole-path ask is
  all-or-nothing, so a train never holds half a route it cannot finish when
  there are no signals. Still deadlocked: two trains with a single platform at
  each end swapping places (each holds its platform and needs the other's); give
  stations two platforms, or loop the line one way with signals. There is no
  timeout or back-up manoeuvre, and the planner doesn't route around trains
  (only prefers a free platform), so a passing loop is not used on its own.
- **Stops.** On arrival (`front` at the stop node, stopped) `call_at` runs
  `train_call_at`: per car, cargo from another station is delivered with
  `station_unload` (paid, booked as income like `call_at`, `Event::Income`) if
  the station takes that; then each car with room takes `station_load` for its
  own kind. Dwell is `TRAIN_DWELL` (12 ticks, half a day). "Wait to fill" holds
  the train while some car with room has more to come (`train_can_fill`,
  `can_fill_what`).
- **Rendering.** `models::train::draw` (called from `models::vehicles::build`):
  locomotive in the company's colour, coaches silver with a stripe, wagons open
  with their load. `piece_spine` in `models/rail.rs` is now public.

### API for rail-ui

```rust
Command::BuyTrain { route: RouteSpec, cars: Vec<CarKind> } // {"type":"buy_train","route":[1,2],"cars":["coach",{"wagon":"ore"}]}
Sim::quote(world, company, &cmd)                  // the price, or the refusal text to show
Sim::train_price(&[CarKind]) -> Money             // for the buy dialog
Sim::price(Price::Vehicle(VehicleKind::Train)), Price::Car(CarClass), Price::Running/CarRunning
Sim::train_fits(station, length_m + tile)         // or just quote the command
Sim::train_view(&Vehicle) -> Option<TrainView>    // inspector data
// TrainView { status: AtStop | Running | WaitingAtSignal | WaitingForTrack | NoRoute,
//             speed_kmh, top_speed_kmh, length_m, cars: Vec<CarView { kind, carried, capacity }> }
Vehicle::{kind(), passengers() /* all cars */, capacity, train, profit_*}
Train::{cars, length_m(), capacity(), carried(), speed_kmh(), top_speed()}
CarKind::{Coach, Wagon(Cargo)}, ::name(), ::capacity(), ::carries()
VehicleKind::ALL includes Train; `calls_at(StationKind::Rail)` gives Train.
Sim::running_cost(&Vehicle), Sim::vehicle_value(&Vehicle)
```

Routes on rail stations use the ordinary route commands (`CreateRoute`,
`EditRoute`, `SetWaitFull`). Wagons need a route whose stops get and take that
cargo (`Sim::route_cargoes`). Not built: a depot (trains appear at the first
station), timetables.

## UI (Wave 2 `rail-ui`)

- **Buy a train** (Timetable window, `windows/timetable.rs`): a route of rail
  stations shows `BUY A TRAIN...`, which turns the right side into the consist
  builder (`Timetable::consist`): the locomotive, each car (X removes it), `+ COACH`
  and one `+ <CARGO>` per cargo the route's stops get and take
  (`Sim::route_cargoes`), size, top speed, capacity, yearly running cost. The
  bar shows `Sim::quote` for `Command::BuyTrain` (price against cash, or the
  refusal, e.g. no platform fits) and `BUY THIS TRAIN`; `BACK TO STOPS` returns to
  the stop list. Clicks: `BuildTrain`, `AddCar`, `RemoveCar`, `BuyTrain`, `CloseTrain`.
  Wait-to-fill toggles and stop lists work as for roads (`StationKind::Rail`
  maps to `VehicleKind::Train` via `calls_at`; the NEW BUS tool only takes bus stops).
- **Train inspector** (`inspect/vehicle.rs`): status from `train_view`
  (`TO <stop>`, `AT <stop>`, `WAITING AT A SIGNAL`, `WAITING FOR TRACK`, `NO TRACK TO
  <stop>`), speed and top speed, length, each car's load; `ADD ONE [N]` buys another
  with the same consist. The Assets window lists trains and, in the route picker,
  rail routes for them.
- **Station inspector** (`inspect/station.rs`): platform count and each
  platform's tiles and metres, cargo got and taken, passengers and cargo waiting.
- **Signals**: tools `BLOCK SIGNAL` and `PATH SIGNAL` (`tools/signal.rs`, in the
  rail menu `3 3 3` and `3 3 3 3`): drag from a tile of your track to the next
  along it, the way trains go; the signal stands on that link (node = next tile,
  heading). Dragging the same way over a signal of that kind removes it, over the
  other kind swaps it. Ghost and price come from `Sim::quote`. Drawing:
  `render/models/signal.rs`, called from `models::vehicles::build` every frame
  (lights follow `RailState::aspect`, so it isn't a layer): a post on the right of
  the track, a head with red and green lamps facing oncoming trains, a white cap
  for block and a blue cap for path.
- The rail station tool and the train use `Icon::Train` (`traffic-light.svg` for signals).

## Monorail (Wave 3 `monorail`)

`TrackKind::Monorail` is built with `BuildTrack { path, kind: "monorail" }` and
lifted with `RemoveTrack` (the kind is read from the tile). Code:
`src/sim/rail/monorail.rs` (limits, tests), kind arms in `rail/build.rs`,
`stations.rs`, `rail/train.rs`, `rail/trains.rs`; drawing in
`render/models/monorail.rs`; tool in `game/tools/rail.rs`.

- **Elevated guideway.** `TrackKind::elevated()` is true for monorail. It takes
  a tile for its pillar only, so on a tile with a road it skips the level
  crossing rule: the beam may run along, across, bend or branch over any road
  shape, and the road stays usable (`check_links`, `track_tile_cost_of`).
  `road_over_track` and `road_tile_cost` let roads be built (and planned) under
  a beam: the price is a plain road tile. Water, buildings, stops, platforms and
  another company's track still block it. The layer holds one kind per tile, so a
  monorail cannot pass over heavy rail (nor heavy track over a monorail):
  `RAIL IN THE WAY` / `MONORAIL IN THE WAY`. Kinds never join, so each is a
  separate network.
- **Limits (documented, per kind).** Steepest link `MONO_MAX_GRADE` 0.40
  (heavy 0.25), steepest tile `MONO_MAX_TILE_SLOPE` 1.0 (heavy 0.75). Curves:
  the piece set is shared (a 90 degree turn in one tile is still not a piece, so
  `TOO SHARP A TURN` is the same), but a monorail rounds the 45 degree pieces at
  `MONO_CURVE_KMH` 70 (heavy 45) and loses less speed on grades (`CLIMB_LOSS`
  1.0 vs 2.0): "sharper" curves in effect, not in geometry.
- **Prices** (1950 dollars, `Price::Mono*`, table in `economy.md`): $400,000 / km
  to lay (heavy $120,000), slope extra 30%, $40,000 / km to lift, upkeep
  $1,500 / km / yr (heavy $2,500). `Sim::track_upkeep(company)` sums by kind.
  Council permits and ratings are as for heavy track (`Act::BuildRail`).
- **Stations.** A monorail station is a `StationKind::Rail` station whose
  platforms stand on monorail track: same `BuildRailStation` command and tool
  (the preview says `MONORAIL STATION`), same platform rules (plain straight
  track, no road under it). A station is all one kind (`A STATION IS ALL RAIL OR
  ALL MONORAIL`); `Sim::station_track(id)` gives it. Priced with
  `Price::MonoStation` / `MonoPlatform` / `MonoPlatformRemove`. Drawn as a raised deck
  at beam height with its canopy (`models::platform`, `lift`).
- **Trains.** `VehicleKind::Train` with `CarKind::Monorail` cars:
  `Command::BuyTrain` with `cars` equal to `train::monorail_preset()` (a driving
  car and `MONO_CARS` = 3 cars, 15 m each, 80 passengers each, passengers only; any
  other set is refused). `Train::track()` is the kind; `Train::dynamics` gives
  acceleration 1.5 / braking 1.4 m/s^2 (heavy 1.0 / 1.2), top speed 110 km/h.
  A monorail only runs on monorail stations and a diesel train only on rail ones
  (`X IS NOT A MONORAIL STATION`); mixed routes have no track connection anyway.
  Price: `Price::MonoPower` + 3 `Price::Car(CarClass::Monorail)`, running
  `MonoPowerRunning` + 3 `CarRunning(Monorail)`.
- **Signals and reservation: reused unchanged.** Signals, blocks and
  reservations are by tile and link, so they work on monorail track (placed with
  the same tools; the post is drawn as a mast from the ground), and the trains'
  reservation, replanning and wreck logic is shared.
- **Rendering.** `models::monorail` (layer `monorail`): a pillar with a cap at
  every tile centre, a concrete beam (1.6 m wide) 6 m (`ELEV_M`) above the
  ground along the track pieces. Trains (`train::monorail_car`, straddling the
  beam with a cab on the driving car) and platforms stand at `monorail::lift`.
- **UI.** Rail menu: `MONORAIL` tool (after the signals; drag or click point to
  point as for track, straight and diagonal runs only, no planned detours). In
  the timetable, a route of monorail stations buys the fixed set (`BUY A
  MONORAIL`, no add or remove car buttons); the inspector lists its cars.
- **Not done.** Monorail over heavy rail or water (one kind per tile; no
  bridges); 90 degree single-tile turns; a monorail-specific planner; a distinct
  rating cost for elevated track; monorail freight.

## How Wave 2 attaches

- **Signals** sit on a link of a tile: `(Tile, Dir8)` facing a heading, i.e.
  the same key as a `TrackNode`. Store them in a separate map in
  `RailState` (or a `SignalState`) behind `#[serde(default)]`; a block is the
  set of tiles reachable between signals by walking `exits`. Junction tiles
  (more than one piece) belong to one block. Removing track must remove
  signals on it (`RailState::remove` is the one place).
- **Platforms** (done, see "Stations"): runs of plain straight tiles in one
  line; a station is a set of parallel runs; track edits under them are refused.
- **Trains** (done, see "Trains"): `VehicleKind::Train` in `Sim::vehicles`,
  a trail of `TrackNode`s plus distance along it; speed limits from
  `Dir8::turn` and `rail::grade`.
- **Trams** (done, see "Trams"): `TrackKind::Tram` on road tiles; the
  rail-trains motion code runs them. Monorail (Wave 3): elevated, so it can
  ignore roads and buildings below.

## Trams (Wave 3 `trams`)

Streetcars: tram track laid in roads, and trams that run on it with the
train code. Code: `sim/rail/trains/tram.rs` (stops, connectivity, buying),
hooks in `rail/{mod,build,train,trains,signals}.rs`, `render/models/tram.rs`,
`game/tools/tram.rs`.

### Track

```json
{"type": "build_track", "path": [[10, 4], [11, 4], [11, 5]], "kind": "tram"}
{"type": "remove_track", "tiles": [[11, 4]]}
```

- **Rules.** Every tile of the path must already have road (`TRAM TRACK GOES
  ON ROADS`), every link is orthogonal and runs along a road link in both
  tiles (`TRAM TRACK FOLLOWS THE ROAD`), any road, any owner (town streets
  too). The track on a tile is one company's and of one kind: heavy rail can't
  take a tile with tram track (`TRAM TRACK IN THE WAY`), and a rival's track
  on a tile (`OWNED BY`) keeps you off it. Slopes: only the link grade limit
  (`MAX_GRADE`); the road already passed the tile slope check, so tram track
  has no earthworks charge. Roads may be joined to a road that carries tram
  track (`road_over_track` returns 0 for tram tiles), but the road can't be
  lifted from under it (`REMOVE THE TRAM TRACK FIRST`); bulldozing a road
  with track lifts the track first. No signals on tram track (`TRAMS RUN
  WITHOUT SIGNALS`). The heavy-rail level-crossing rule is untouched.
- **Pieces.** `TrackKind::joins`: tram track also makes a piece of two links
  90 degrees apart (a street corner in one tile), where heavy rail needs 135.
  `exits`, `pieces_of`, `loose_links_of` and `links_valid_for` take the tile's
  kind. A corner is drawn as the usual quadratic piece (a tight quarter curve).
- **Prices** (`Prices`, 1950 dollars): `Price::TramTrack` $40,000 a km (heavy
  $120,000), `TramRemove` $4,000 a km, `TramUpkeep` $800 a km a year per track
  tile, charged with road upkeep in `end_month`. The tram itself:
  `Price::Vehicle(Tram)` $38,000, `Running(Tram)` $12,000 a year (a PCC car).
- **Authority.** `BuildTrack` and `RemoveTrack` already ask the council for
  `Permit::Build` / `Demolish` per tile, and record `Act::BuildRail`; trams
  ride on that unchanged (a tile that already has track needs no new permit).
- **Stops.** A tram calls at an ordinary road stop (`StationKind::Bus`) whose
  tile has tram track. `quote_build_stop` now accepts a tram tile (heavy track
  is still `TRACK IN THE WAY`). Passenger loading, catchment, ratings, wait-full
  orders and fares are the bus stop's, via the shared train stop code.

### Trams

- `VehicleKind::Tram` (spec: 70 passengers, 50 km/h, dwell 8, calls at
  `StationKind::Bus`), a `Vehicle` with `train: Some(..)` holding one
  `CarKind::Tram` car (`CarClass::Tram`, priced at 0: the price is the
  vehicle's). `Train::is_tram()`; no locomotive, length 16 m
  (`TRAM_LEN_M`), top speed from the car. `Train::car_poses` draws one box.
- **Commands.** `Command::BuyTram { route }` (`{"type":"buy_tram","route":[1,2]}`):
  a route of road stops, every one with tram track, each joined to the next
  by tram track (`Sim::tram_route`), room for the body behind each stop, a free
  stop at the first. Refusals: `NO TRAM TRACK AT <s>`, `NO TRAM TRACK FROM <a>
  TO <b>`, `NO ROOM FOR A TRAM AT <s>`, `NO FREE TRACK AT <s>`. `SellBus`,
  `SetRoute` (via `train_fits_stops`: a tram only fits a tram route) and
  `EditRoute` work as for trains. A route of bus stops on tram track fits both
  buses and trams.
- **Stops without platforms.** `Sim::tram_stops(id, length)` makes the
  `PlatformStop`s the train code expects: the stop tile as the nose, facing
  each of the four ways the track allows, and the tiles behind (walking back
  along the track, straight on if it has it, round corners, `need` tiles).
  `stop_trail` gives each trail node the heading it was entered with, so a stop
  after a corner works. A tram may turn round on the spot at a stop tile
  (`turned_train`), so a line out and back works with one tram.
- **Motion.** Everything else is the train code: reservation by tile, `Train::
  speed_cap`, planning over `TrainGraph`. Differences: 90 degree corners are
  taken at `CORNER_KMH` (12) and a tram waits anywhere in the street, not only
  before signals (`reserve_ahead`: `anywhere`), so it can clear a stop for
  another tram.
- **Road sharing (simplification).** Trams and road vehicles don't see each
  other. Road vehicles drive free of reservations anyway (the road sim has no
  collisions or queues), so a tram never blocks a bus and a bus never blocks a
  tram; the tram only waits for other trams holding the tiles ahead. A tram
  stands on the road centre line, buses in their lane. No traffic lights,
  no mixed-traffic slowdown.
- **Deadlock.** Tiles are held whole by one tram. Two trams on a loop
  (a ring of road with tram track round it) trade stops without trouble
  (tested), but on a line with a dead end at each end a second tram deadlocks
  the first at the terminus: a tram turns round on a stop tile and needs the
  tiles the other holds behind it. Run one tram per out-and-back line, or loop
  the line. There is no double track.
- **UI.** Tool `BUILD TRAM TRACK` (`tools/tram.rs`, last in the rail menu after the monorail tool, `3 3
  3 3 3 3 3 3`): click a road tile, then another; track goes along the shortest road
  path between them (`find_path`), chaining until right-click. The preview tints
  road tiles and quotes the price from `Sim::quote`. The Timetable window shows
  `BUY TRAM` beside `BUY BUS` when the route's stops are on connected tram
  track (`Click::BuyTram`); the vehicle inspector shows a tram like a one-car
  train, and `ADD ONE` buys another tram; the Assets route picker offers a tram
  only tram routes. Drawing: `render/models/tram.rs` (a paler paving strip down
  the roadway, two flush rails, over the road's paint) and `models::train` (a
  cream and company-colour car with a pantograph).

### Not done

- No depot (trams appear at the route's first stop), no double track, no
  traffic interaction, trams don't give way at road junctions.
- A tram can't share a tile with heavy track at all (a level crossing of
  tram over heavy rail is refused).

## Open questions

- Bridges and tunnels (track over water or roads, through hills).
- Whether rivals should build rail (Wave 3), and whether the road planner
  should learn to make level crossings so rival roads aren't walled off by
  player track.
- Grade limits and prices need tuning with real trains (economy track).
- Town street growth avoids track (`site_free`); the cities track should keep
  using `site_free`/`tile_use` when it rewrites growth.

## Rival rail (Wave 3 `rail-rivals`)

Built-in rivals (`src/sim/rival.rs`, siting and building in
`src/sim/rail/rival.rs`) run heavy rail alongside their buses. Everything
goes through `Command`s, so the rival pays from its own cash, needs the town
permits, and `track_site` keeps its track off anyone else's tiles (a rival's
network never joins the player's).

- **When.** After `RAIL_FROM_DAY` (150) days, on one turn in `RAIL_EVERY` (3),
  with even odds from the sim RNG, and only if cash covers the reserve plus a
  train, stations and a minimum of track (all from `Prices`). Otherwise the
  turn falls through to the road/bus link as before.
- **Which pair.** Towns 360 to 1800 m apart scored by the smaller population
  and distance, or an industry that makes a cargo and one that takes it. One
  of the best three is picked at random. Every pair tried is recorded in
  `Company::tried` (rail keys have bit 15 set, freight bit 14, so no new
  state and no save change), so a refused plan is never retried.
- **Terminal.** Each end is a two-platform station (see the diagram in
  `rail/rival.rs`): a switch splits the entry line into two parallel
  platform tracks that end in dead-end stubs. Sites are open, level ground
  near the town or industry, facing the other end, scored by people covered
  (towns) or nearness (industries). Platform length fits the train.
- **Line.** `plan_track` between the two entries; the prelim line must clear
  both terminals and leave each at an angle that joins. The terminals are
  built first and the line is planned again against their real links, then
  stations, then `BuyTrain` (two coaches, or three wagons of the cargo).
- **Running it.** A busy rail station gets a second train on the route
  (`MAX_TRAINS_PER_ROUTE`); losing trains are sold with the buses.
- **No signals** are placed: two platforms per terminal and at most two
  trains per route keep deadlock unlikely, not impossible (see the open item
  in `parallel-plan.md`). A failed build after the terminals stand leaves
  the track behind (the rival is out that money).
