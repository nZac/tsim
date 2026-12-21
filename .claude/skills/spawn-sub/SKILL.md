---
name: spawn-sub
description: Implement an assigned Transportation Sim task in a dedicated worktree and hand verified commits back to the spawn-master coordinator. Use when assigned a task by that coordinator.
---

# Implement an assigned task

Use the [shared glossary](../../../.claude/skills/GLOSSARY.md). Work from the assigned checkout and confirm its branch with Git before editing. Follow applicable `AGENTS.md` instructions and read the relevant design section. Stay within assigned files. Coordinate any change to a shared interface or another agent's files before editing those areas.

- Keep simulation work deterministic. Route gameplay mutations through the shared command path, keep quotes consistent with application, and use world scale when converting tile distances or footprints.
- Preserve existing saves and serialized commands unless the design explicitly changes their compatibility contract. Check a relevant old-save fixture when touching persistence.
- Run focused tests for the task. Verify a headless scenario when it can demonstrate the result. For rendering or UI changes, capture and inspect a screenshot from a repeatable seed with an isolated `SIM_SAVE_DIR` when a display or GPU is available.
- Commit only task-owned changes to the assigned branch. Organize commits around complete, reviewable behavior with the tests it needs. Leave pushing and merging to the coordinator.
- Coordinate the rebase onto the integration tip before handoff. Rerun the relevant checks after rebasing. Report conflicts or newly overlapping changes to the coordinator.

Report the commit IDs, what changed, the checks and outcomes, and any gap or follow-up. Keep it under ten lines.
