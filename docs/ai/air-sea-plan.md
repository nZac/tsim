# Plan: sea and air travel

Generated plan. Nothing here is built. It follows the same rules as
`parallel-plan.md` (worktrees, file ownership, no save-version bumps,
`Prices` table, metres via `Scale`, deterministic sim). Start it after the
balance and industries branches have merged into `3d`.

## What it adds

- **Sea:** harbours on the coast, ships that sail between them over water.
  Cheap per tonne, slow, good for bulk cargo and for reaching across water
  that roads and rail cannot cross.
- **Air:** airports on flat land, aircraft that fly in a straight line
  between them. Fast and expensive, good for passengers over long distances.

Both slot into what exists: `StationKind`, `VehicleKind`/`VehicleSpec`,
`Carries`, `Command` (JSON is the agent protocol), `Price`, routes and
orders (wait to fill), the Assets window, route editor and timetable.

## What the code gives us

- `VehicleSpec.stop: StationKind` already ties a vehicle kind to the stops it
  calls at; trains and trams were added this way. `StationKind` has
  `gathers_passengers()` and `gathers_cargo()` capability methods, and
  `Sim::station_covers`/`station_reaches` decide catchment, so a new station
  kind is mostly new match arms.
- `call_at` is the one stop-call path (unload, load, fares, freight pay), and
  `dwell_step` is the one dwell state machine. New vehicles reuse both.
- `path::astar` over a `Graph` trait: ships can search water tiles with it.
- `World` knows the water: `sea_level`, `tile_is_wet(x, z)`, `water_step`.
  The sim does not yet have a cheap "is this tile water / coast" query.
- `TileUse` is a struct of layers, so docks and airports are new fields.
- Rail's reservation (`rail.try_reserve`) is the model for berths and runways.

What does not exist: a vehicle that moves off a road or track network, a
height above ground for vehicles, and transfers (cargo or passengers handed
from one vehicle to another).

## Design

### Shared groundwork (one small track, first)

1. **Water queries in the sim.** `Sim::is_water(tile)` (all four corners
   below sea level), `Sim::is_coast(tile)` (land with water on a side), and
   `Sim::water_tiles` cached per world, since terrain never changes.
2. **Free movers.** Buses follow `path` and `waypoints` already; ships do the
   same over a water path. Aircraft follow two waypoints with a height. Add
   the idea of *how a vehicle moves* to `VehicleKind` (`Road`, `Rail`, `Water`,
   `Air`) so `drive`, `train_tick` and the new motion code are chosen by one
   match, not by `train.is_some()` checks.
3. **`VehicleKind::{Ship, Aircraft}`, `StationKind::{Harbour, Airport}`,
   `Category` and `Price` variants,** each with `spec()` entries, so the other
   two tracks only fill them in. Old saves must still load (serde defaults).
4. **`TileUse` fields** `dock: Option<StationId>` and `airport: Option<StationId>`.
5. Extend the kind-keyed UI tables (Assets window, route editor, timetable,
   inspector) so a new kind appears by adding a table row, not by editing
   every `match`.

### Sea

- **Harbour:** a dock built on a coast tile (water on at least one side),
  plus an optional pier of 1 to 3 land tiles. Catchment like a truck stop
  (cargo from industry in reach) plus passengers like a bus stop, so one
  harbour serves both. Berths: 1 for a dock, up to 3 for a pier. A berth is
  reserved while a ship is loading; others queue offshore.
- **Water graph:** nodes are water tiles, 8 neighbours, no corner cutting
  across land. A* with an expansion cap scaled to world area, like roads. The
  path is cached on the vehicle (`path`, `waypoints` as for buses) and
  re-planned when it fails. Ships cannot leave the water, so a route is
  refused with "NO SEA ROUTE FROM A TO B" when the graph is disconnected.
- **Ships:**
  - Ferry: passengers only, small, fast for a ship.
  - Coaster: bulk cargo (ore, food, steel, goods), slow, large capacity,
    low running cost per tonne.
  - 1950 numbers go in `docs/ai/economy.md` (see Economy).
- **Why it is fun:** islands and coasts become reachable, and a cheap, slow,
  high-capacity option exists beside trucks and trains. Water costs nothing
  to build; the cost is in the two harbours.

### Air

- **Airport:** a footprint of flat land with a runway and a terminal, in
  classes: *airstrip* (1 runway, short, small aircraft), *regional*,
  *international* (long runway, more gates). Needs a minimum nearby
  population for passenger traffic to be worth it; catchment is large
  (several km) because passengers drive in from far away.
- **Runway use:** one aircraft at a time (reserved, like a rail block).
  Arriving aircraft hold in the air until it is free; departing ones wait in
  the apron. States: `Loading` -> `Taxi` -> `Takeoff` -> `Cruise` -> `Landing`
  -> `Loading`. Distance flown is the straight line, so no path search, no
  getting `Lost`.
- **Aircraft:** DC-3 class first. Passengers, plus light freight (goods).
  Range and runway length limit which aircraft use which airport, so bigger
  airports unlock bigger aircraft.
- **Town reaction:** airports are noisy. `authority.rs` already tracks the
  company's standing with a town; an airport lowers it for houses near the
  runway (a rating penalty, not a block).
- **Why it is fun:** a late, expensive step for long routes and big towns,
  with real design choices (class, runway length, where).

### Interaction with the rest

- **No transfers in v1.** Passengers and cargo come from the station's own
  catchment, as they do for buses and trains. Big catchments keep air and sea
  useful without a feeder-bus network. Transfers are a possible later
  feature and would change every vehicle kind, so they are a separate
  decision (see Decisions).
- **Mixed routes** are refused as they are now (`BUS STOPS AND TRUCK STOPS
  CANNOT SHARE A ROUTE`); a route is all harbours or all airports.
- **Rivals** start without ships or planes. Teaching them is Wave C, after
  the player side is balanced.
- **Industries window:** an industry reached by a harbour counts as served.
  This works for free if `station_reaches` is used everywhere.

### Rendering

- `render/models/`: `ship.rs`, `aircraft.rs`, `dock.rs` (pier, crane),
  `airport.rs` (runway markings, apron, terminal, tower). One file each, one
  registration line each, as for rail models.
- Aircraft need a height: the vehicle pose gains a `y` offset (cruise
  altitude, climbing and descending), with a ground shadow. Ships ride the
  water surface at `sea_level` with a small bob.
- Water currently reads as terrain below `sea_level`; the harbour tool
  previews on land tiles at the coast.

### Game / UI

- Toolbar: a **Sea** group (build harbour, with a pier length option) and an
  **Air** group (build airport, class picker). Previews show catchment and
  why a spot is refused (inland, too steep, too close to a town edge).
- Buying: Assets window and route editor list ships and aircraft by the kind
  tables above; the vehicle inspector shows altitude/speed for aircraft and
  berth status for ships.
- Help panel and `wiki/how-to-play.md` get a section each.

### Economy (1950 base, in `Prices`, tied to `Scale`)

Starting points; the balance pass tunes them (and the new difficulty
setting scales them). Real figures give the shape:

| Item | Idea |
|---|---|
| Dock / pier | Cheap per berth, pier priced per tile of length; harbour upkeep per year |
| Airstrip / regional / international | Steeply rising: runway per km plus terminal; upkeep dominates for big airports |
| Ferry, coaster | Coaster costs several buses; running cost per year like a locomotive |
| DC-3 class aircraft | Cost between a locomotive and a coaster; high running cost |
| Fares and freight | Air: highest per km, steady with distance. Sea: lowest per t-km. Both use `TRAFFIC_FACTOR` and `delivery_pay` like the others; speed is in km/h through `Scale` |

All prices go through `Sim::price`, so inflation and difficulty apply.

## Tracks and ownership

| Track | Owns | Delivers |
|---|---|---|
| **`air-sea-core`** (first, small) | `src/sim/mod.rs`, `command.rs` (variants only), `vehicles.rs` kind plumbing, `tile_use.rs`, `src/world.rs` water queries, kind-keyed UI tables | Shared groundwork items 1 to 5 above, with empty ship and aircraft specs that compile and save |
| **`sea`** | new `src/sim/sea/`, `src/render/models/ship.rs`, `dock.rs`, `src/game/tools/harbour.rs` | Harbours, water graph, ships, buy flow, berth reservation, tools, models, tests, docs |
| **`air`** | new `src/sim/air/`, `src/render/models/aircraft.rs`, `airport.rs`, `src/game/tools/airport.rs` | Airports and classes, runway reservation, flight states, aircraft, town noise, tools, models, tests, docs |
| **`air-sea-rivals`** (after both) | `src/sim/rival.rs`, `rail/rival.rs` pattern | Rivals build harbours and airports and run routes |
| **`air-sea-balance`** (last) | `economy.rs` tables | Tuning, difficulty scaling, wiki |

`sea` and `air` run in parallel after `air-sea-core` merges; merge `sea`,
then `air`. Each adds its own `Command` variants (`BuildHarbour`,
`BuildAirport`, `BuyShip`, `BuyAircraft`), documented in
`docs/ai/agent-protocol.md`, with tests that drive them through the agent
protocol. No save-version bump: all new state is behind `#[serde(default)]`.

## Risks

- **Water on the grid:** coast tiles and diagonal water gaps will confuse
  pathing. Mitigate with a conservative rule (a ship may only move between
  tiles that are both fully water) and tests on a generated coast.
- **Small worlds with little water:** sea is useless. Offer the harbour only
  when the world has enough coast, and make the new-game water setting say so.
- **Aircraft on a finer grid:** speeds in km/h cover many tiles per tick;
  step the movement in sub-steps like `drive` does so nothing teleports.
- **Runway deadlocks:** two aircraft each holding what the other needs. A
  single runway reservation with a hold queue avoids it; test with many
  aircraft on one airport.
- **UI sprawl:** two more toolbar groups. Keep them to one menu each.

## Decisions for the user

1. **Transfers.** v1 has none. Air and sea would be much stronger with
   feeder routes, but that touches every vehicle kind. Recommended: skip for
   now.
2. **Eras.** All kinds from 1950, or aircraft and ships that appear by year
   (DC-3 first, jets from the late 50s)? Recommended: a small vintage table
   after v1, not in it.
3. **Ferries carrying road vehicles** (cars, trucks across a strait)? Large
   feature; recommended: no.
4. **Airports and town opinion:** noise penalty as above, or no reaction?
   Recommended: penalty, small.
5. **Passengers and cargo on one ship or plane** (mixed), or one cargo per
   vehicle like trucks? Recommended: ferries and aircraft carry passengers,
   coasters carry one cargo, aircraft carry passengers only in v1.

## Agent brief additions

- Read this file, `parallel-plan.md`, `dev-guide.md`, `agent-protocol.md`
  and `economy.md` first.
- Reuse `call_at`, `dwell_step`, `buy_on_route`, `next_vehicle`,
  `chain_press`/`chain_release` and `astar`; do not copy them.
- Use `Prices`, `Scale` and the sim RNG; integer money; no wall clock.
- Finish with `cargo fmt`, clippy with `-D warnings`, `cargo test`, and a
  `--screenshot` of the new models. Commit on your branch; do not merge.
