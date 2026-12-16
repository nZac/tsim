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
- Tram track (Wave 3) will share any road tile: the crossing rule is for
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
  heavy; others are refused ("NOT AVAILABLE YET").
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
Not built yet: a signal tool and rendering.

## How Wave 2 attaches

- **Signals** sit on a link of a tile: `(Tile, Dir8)` facing a heading, i.e.
  the same key as a `TrackNode`. Store them in a separate map in
  `RailState` (or a `SignalState`) behind `#[serde(default)]`; a block is the
  set of tiles reachable between signals by walking `exits`. Junction tiles
  (more than one piece) belong to one block. Removing track must remove
  signals on it (`RailState::remove` is the one place).
- **Platforms** are runs of plain straight tiles (`RailState::straight(t)`
  gives the axis) in one line; a station is a set of parallel runs. Stations
  can keep their own tile set and refuse track edits under them through
  `TileUse` (add a `rail_station` field) and a check in `check_links`.
- **Trains** are `VehicleKind::Train` in `Sim::vehicles`; their position is a
  `TrackNode` plus progress along the piece. Piece geometry for drawing
  trains is `piece_spine` in `models/rail.rs` (make it public); for speed
  limits, the turn between heading and link (`Dir8::turn`) and
  `rail::grade`.
- **Trams** (Wave 3): `TrackKind::Tram` on road tiles. Lift the "not
  available" refusal, and in `check_links` and `road_over_track` let trams
  follow any road links instead of the crossing rule. Monorail: elevated, so
  it can ignore roads and buildings below.

## Open questions

- Bridges and tunnels (track over water or roads, through hills).
- Whether rivals should build rail (Wave 3), and whether the road planner
  should learn to make level crossings so rival roads aren't walled off by
  player track.
- Grade limits and prices need tuning with real trains (economy track).
- Town street growth avoids track (`site_free`); the cities track should keep
  using `site_free`/`tile_use` when it rewrites growth.
