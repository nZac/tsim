# Parallel plan: structure, trains, scale, cities, economy

Generated coordination plan. Agents work in their own git worktrees and merge
into the `3d` branch, where the user does integration testing.

## Rules for every agent

- Worktree: `git worktree add ../sim-<track> -b <track> 3d`. Work only there.
- **File ownership.** Each track owns the files listed for it. Outside them,
  only small hooks are allowed: a match arm, a `mod` line, a registration call.
  If you need more than that in someone else's file, stop and report.
- **Saves.** No save-version bumps. New state goes behind `#[serde(default)]`
  so old saves load and parallel branches don't collide.
- **Prices** come from the `Prices` table (after Wave 0), never new constants.
- **Distances** are in metres via the world scale (after Wave 0), not raw tiles.
- **Determinism.** Sim code uses the sim RNG and no wall clock.
- **Before merging:** `git rebase 3d`; `cargo test`; `cargo clippy --all-targets
  -- -D warnings`; for visual work, `--screenshot` and look at the PNG.
- **Merge:** the coordinator merges `--no-ff` into `3d`, one branch at a time.
  Agents finish with a clean, rebased branch and a short report: what changed,
  hooks added in files they don't own, anything left undone.
- Document what you built in `docs/ai/` (generated docs only; never edit
  `docs/human/`).
- Commit messages end with the co-author line from the session.

## Status (2026-12-15)

Wave 0 and Wave 1 (orders, economy, rail-core, cities, scale) are merged into
`3d`. Wave 2 has not started. Open items: rebalance prices on the 6 m grid
(rivals lose money early; the balance report shows $0.13-0.63M by 1958);
Wave 2 questions are in `docs/ai/rail.md`.

## Resuming (for a new coordinator session)

1. Read this file, `docs/ai/structure-review.md` (background), `docs/ai/rail.md`
   (track design and the Wave 2 open questions), `docs/ai/economy.md` and
   `docs/ai/dev-guide.md`.
2. First, one small agent: rebalance prices/fares on the 6 m grid (`economy`
   owns `sim/economy.rs`; target the old balance report range, rivals
   $0.5-2.2M by 1958, no bankruptcies; `cargo test --release balance_report
   -- --ignored --nocapture`).
3. Settle the Wave 2 open questions in `docs/ai/rail.md` with the user
   (reversing, signal placement, platform locking, bridges/tunnels).
4. Launch Wave 2: `rail-signals` and `rail-stations` can start together;
   `rail-trains` needs the signal reservation API (agree it first, as Wave 0
   did with A0); `rail-ui` last. Each agent gets the brief template below plus
   its row; the coordinator merges one branch at a time into `3d`.

## Wave 0: structure (gate; starts when current agents have merged)

### 0.1 Review (1 agent, read-only)
Report in `docs/ai/structure-review.md`: misplaced code, duplication, missing
abstractions, oversized files, and a cut list grouped by A/B/C below. The user
approves the list before 0.2 starts.

### 0.2 Refactor

The cut list and the exact contracts are in `docs/ai/structure-review.md`
(sections 2 and 3); that document is the spec for A, B and C. Order:

1. **B1** clippy clean on `3d` (done by the coordinator).
2. **A0** contract commit: types only, as in review section 3. B and C branch
   after it merges.
3. **A, B, C in parallel**; merge A, then C, then B.

Ownership changes from the review: B also owns `src/settings.rs`; A also owns
`src/headless.rs`, `src/agent_server.rs` and the `Scale` type in `src/world.rs`.
A must not put `#[deprecated]` on constants B still uses until B has merged.
New `Sim` state goes in `Default` sub-structs (e.g. `rail: RailState`) so a new
field is one line.

| Track | Owns | Seams to deliver |
|---|---|---|
| **A `refactor-sim`** | `src/sim/**`, `src/save.rs`, `src/agent.rs` | `Command` split per subsystem; generic `Network`/graph + pathfinding (roads first, rail later); `VehicleKind` so bus/truck aren't special-cased; `Prices` table in `Sim` replacing price consts; world scale (metres per tile) used for speeds, catchment, fares |
| **B `refactor-game`** | `src/game/**`, `src/ui/**`, `src/main.rs` | Split `game/ui.rs` and `game/window.rs` into panels; tool registry (one file + one registration per tool); inspector registry |
| **C `refactor-render`** | `src/render/**` | Mesh/structure registry so new models are separate files; one place for world-to-render scale |

Merge order: A, then B and C rebase onto it. A keeps old call sites compiling
(re-exports) where it can, to keep B/C rebases small.

## Wave 1: in parallel

| Track | Owns | Delivers |
|---|---|---|
| **`rail-core`** | new `src/sim/rail/`, `src/render/rail.rs`, `src/game/tools/rail.rs` | Owns also `sim/command.rs` and `sim/mod.rs` for rail variants and fields. Track stored as its own per-tile layer (trams will share road tiles; `TileUse` allows road + tram). Track network (straight, diagonal, curves, slopes, junctions), build/remove + costs, `TrackKind { Heavy, Tram, Monorail }` (only Heavy built now), rendering, save/load |
| **`economy`** | `src/sim/economy.rs`, `Prices` | Sets all `Price` values (other tracks add their own variants as hooks). Owns the demolition cost formula; cities owns the opinion/authority reaction. Realistic 1950 base prices tied to metres per tile; yearly inflation index applied to prices, running costs and fares; demolition priced by what is destroyed; finance panel shows nominal values |
| **`scale`** | `src/world.rs`, `src/render/camera.rs`, terrain mesh, world-scale constant | Keeps legacy saves loading via the `grid=` save key; owns fixing coordinate-based tests across `sim/**` (update, don't delete). Finer grid (~2x tiles per side for the same land), retune sizes S–2XL, smaller model scale, subtler grid lines, farther default camera |
| **`orders`** | per-stop route orders in `sim/routes.rs`; the stop-call logic in `sim/vehicles.rs`; the route editor and timetable UI | **Wait to fill**: a per-stop flag on a route ("load until full"). A vehicle at that stop stays until it is full or nothing more can arrive, instead of leaving empty. Defaults off; old saves load with it off (`#[serde(default)]`). Built on A4's single stop-call path, so trucks, buses and later freight trains all get it. UI: a toggle per stop in the route editor, shown in the timetable and inspector. **Reassign a vehicle**: the sim already has `Command::SetRoute` (agents use it) but no UI sends it. Add a route picker to the vehicle inspector and the Assets window, listing the company's routes that fit the vehicle kind; refusals shown as usual. Small; can go first in Wave 1 |
| **`cities`** | `src/sim/towns.rs`, `src/sim/growth.rs`, new `src/sim/authority.rs`, city building meshes | Zones (residential, commercial, office, industrial) and building tiers; towns extend their own roads; town authority with a per-company rating: permits, refusals, fines; reaction to demolition by any company (rivals included); demand feeding passengers and freight |

## Wave 2: trains (after `rail-core` merges)

| Track | Delivers |
|---|---|
| **`rail-signals`** | Blocks, block and path signals, path reservation; collisions impossible by construction; heavy test coverage |
| **`rail-trains`** | Owns `sim/vehicles.rs`, `sim/routes.rs`. Trains are `VehicleKind::Train` in the existing vehicles list (consist and rail-motion state behind `#[serde(default)]`). Consists (loco + cars), acceleration/braking, curve and slope speed limits, follow reserved paths, depots |
| **`rail-stations`** | Owns `sim/stations.rs`, `sim/freight.rs`. Multi-tile platforms, catchment, passenger + freight loading (reuse freight cargo) |
| **`rail-ui`** | Owns the timetable window and vehicle inspector. Train routes on the shared route model, buy flow, train inspector |

## Wave 3
Streetcars (tram track on roads) and monorail as new `TrackKind`s; built-in
rivals that build rail; balance pass.

## Decisions (2026-12-15)

- **D1 Scale: both.** Finer grid (~2x tiles over the same land; roads,
  buildings and vehicles relatively smaller) plus visual work (subtler grid,
  farther camera, bigger default sizes). The finer grid relies on Wave 0's
  metres-per-tile seam; `scale` must not start before `refactor-sim` merges.
- **D2 Prices: 1950 nominal dollars + yearly inflation** on prices, running
  costs and fares.
- **D3 Wave 0 is a gate.** No feature work until the refactor has merged.
- **D5 Time: real speeds divided by one time-compression factor.** Vehicles
  have real speeds (km/h) and the world has real metres per tile; a single
  `TIME_SCALE` constant slows movement so trips take game days. Running costs
  per year and fares per km stay realistic.
- **D6 Wave 0 cut list approved** (`docs/ai/structure-review.md`): all MUST
  items (A1–A7, B1–B5, C1–C4) plus NICE A8, A9, B6. Defer A10, A11, C5, C6.
- **D4 Agent protocol is out of scope.** The user will extend it later.
  Agents only keep `src/agent.rs` compiling and its tests passing; no new
  ops, fields or legend entries.

## Agent brief template

> You are the `<track>` agent for the transport sim in /home/nzac/j/sim/main.
> Read `docs/ai/parallel-plan.md` (rules + your row), `docs/ai/dev-guide.md`,
> and `CLAUDE.md` if present. Create your worktree from `3d`, do the work in
> your owned files, follow the merge checklist, and finish with a rebased
> branch and the report described in the rules. Do not merge into `3d`
> yourself unless told to.
