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

## Wave 0: structure (gate; starts when current agents have merged)

### 0.1 Review (1 agent, read-only)
Report in `docs/ai/structure-review.md`: misplaced code, duplication, missing
abstractions, oversized files, and a cut list grouped by A/B/C below. The user
approves the list before 0.2 starts.

### 0.2 Refactor (3 agents in parallel)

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
| **`rail-core`** | new `src/sim/rail/`, `src/render/rail.rs`, `src/game/tools/rail.rs` | Track network (straight, diagonal, curves, slopes, junctions), build/remove + costs, `TrackKind { Heavy, Tram, Monorail }` (only Heavy built now), rendering, save/load |
| **`economy`** | `src/sim/economy.rs`, `Prices` | Realistic 1950 base prices tied to metres per tile; yearly inflation index applied to prices, running costs and fares; demolition priced by what is destroyed; finance panel shows nominal values |
| **`scale`** | `src/world.rs`, `src/render/camera.rs`, terrain mesh, world-scale constant | Finer grid (~2x tiles per side for the same land), retune sizes S–2XL, smaller model scale, subtler grid lines, farther default camera |
| **`cities`** | `src/sim/towns.rs`, `src/sim/growth.rs`, new `src/sim/authority.rs`, city building meshes | Zones (residential, commercial, office, industrial) and building tiers; towns extend their own roads; town authority with a per-company rating: permits, refusals, fines; reaction to demolition by any company (rivals included); demand feeding passengers and freight |

## Wave 2: trains (after `rail-core` merges)

| Track | Delivers |
|---|---|
| **`rail-signals`** | Blocks, block and path signals, path reservation; collisions impossible by construction; heavy test coverage |
| **`rail-trains`** | Consists (loco + cars), acceleration/braking, curve and slope speed limits, follow reserved paths, depots |
| **`rail-stations`** | Multi-tile platforms, catchment, passenger + freight loading (reuse freight cargo) |
| **`rail-ui`** | Train routes on the shared route model, buy flow, train inspector |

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
