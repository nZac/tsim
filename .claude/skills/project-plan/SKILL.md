---
name: project-plan
description: Design a Transportation Sim feature and break it into reviewable implementation tasks. Use when asked to plan, design, or sequence work for the game.
---

# Project plan

Use the [shared glossary](../../../.claude/skills/GLOSSARY.md). Start from the goal and the player or developer flow it affects. Ask only for decisions that materially change the design. Read [the game goals](../../../docs/human/goals.md), [the developer guide](../../../docs/ai/dev-guide.md), and the relevant code and plan files. Use any issue or design the user supplies. Search the active tracker when the feature is already tracked.

Use the requested design destination. For a repository plan, prefer an existing related file under `docs/ai/` or a focused `docs/ai/<feature>-plan.md`. Keep substantive decisions in the plan and keep progress updates short.

1. Describe the current behavior, player-visible outcome, acceptance criteria, and open decisions. Link to the relevant code and existing issues. Use a small diagram when a player flow, data flow, or boundary is hard to follow in prose.
2. Trace the happy path through the relevant layers. Start with `src/game/` for UI and tools, `src/sim/` for simulation rules, `src/render/` for scene changes, and `src/save.rs` or `src/agent.rs` for persistence and protocol compatibility. Reuse existing entry points and name the seams a change needs.
3. Cover the material tradeoffs, edge cases, and regression checks. Consider deterministic ticks, quote/apply agreement, existing saves, world scales, and seeded scenarios when they apply. Consider rendering cost, control feedback, and failure handling where affected. Record alternatives that explain a real design decision.
4. Split implementation into independently reviewable changes. Give each task its design section, acceptance checks, expected file ownership, and dependencies. Explicitly mark changes to shared types or interfaces that have to land before dependent work. This is the handoff to `spawn-master`.

Publish issues or comments only when authorized. If publication is requested, use the repo's GitHub tracker or the destination named by the user, check for duplicates, and link each issue to its design section. End with the plan location and any decisions still open.
