---
name: kernel-review
description: Walk through the Transportation Sim architecture one area at a time and prepare cleanup issues. Use when starting or resuming a sim core or architecture review.
---

# Sim architecture review

Start with [the developer guide](../../../docs/ai/dev-guide.md), then read the implementation and its tests for the area being discussed. [The earlier structure review](../../../docs/ai/structure-review.md) records historical decisions. Verify its findings against the current checkout before carrying them forward.

| Area | Start here |
| --- | --- |
| Progression and determinism | `src/sim/mod.rs`, `clock.rs`, `calendar.rs`, `rng.rs` within `src/sim/` |
| World, scale and construction | `src/world.rs`, `src/sim/grid.rs`, `tile_use.rs`, `command.rs` |
| Transport and pathfinding | `src/sim/path.rs`, `roads.rs`, `routes.rs`, `stations.rs`, `vehicles.rs`, `rail/` |
| Economy and growth | `src/sim/economy.rs`, `company.rs`, `industry.rs`, `freight.rs`, `towns.rs`, `growth.rs` |
| Persistence and agent API | `src/save.rs`, `src/sim/compat.rs`, `src/agent.rs`, `src/headless.rs`, `src/agent_server.rs` |
| Game and rendering boundaries | `src/game/`, `src/render/`, `src/ui/` |

For the current area, summarize its responsibilities, show how control and data cross its boundaries, and surface concrete cleanup opportunities. Keep the discussion short and architectural. Check determinism, quote/apply agreement, world-scale units, old-save compatibility, and the JSON protocol when the area touches them.

Draft a compact issue per actionable finding with the current behavior, a file and line, why it matters, and an acceptance check. Identify unverified findings and search for duplicates when the issue tracker is available. This is a review session. Implement changes only if the user requests implementation, and publish issues only when authorized.
