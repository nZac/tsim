---
name: spawn-master
description: Coordinate Transportation Sim implementation across agent worktrees. Use when explicitly asked to run spawn-master, orchestrate, or delegate parallel implementation.
---

# Coordinate implementation

Use the [shared glossary](../../../.claude/skills/GLOSSARY.md). The coordinator splits work, assigns agents, tracks dependencies, verifies results, and integrates commits. Agents implement changes in separate worktrees. Use the current harness's agent tools and available concurrency.

1. Resolve the design and base. Use `main` by default or the branch the user specifies. Find any existing session with `git worktree list` and resume it after checking its branch and status. For a new session, create an integration worktree and branch from the base with `git worktree add -b <branch> <path> <base>`.
2. Keep a local board under `orchestrate/` in the Git common directory when writable, or in a scratch file the session can reopen. Record the base, design, task dependencies, each agent's branch, worktree, assigned files and status, and what merged. Update it when state changes.
3. Split the design into reviewable changes. Assign independent tasks with disjoint file ownership. Queue shared changes to `Command`, save or protocol types, or other interfaces before work that depends on them. Create task worktrees with `git worktree add -b <task-branch> <path> <integration-branch>`.
4. Give each agent its path and branch, the integration branch, the exact task, acceptance checks, owned files and overlapping work. Ask it to load `spawn-sub` and hand back commits with a short verification report.
5. Review each branch's diff and tests against its task and the live integration branch. Integrate one at a time with `git merge --ff-only <task-branch>` in the integration worktree. If the branch diverged, have the task owner rebase and reverify it. Inspect the combined result and run `cargo test` and `cargo clippy -- -D warnings` in the integration worktree. Resolve regressions before advancing dependent tasks.

For a visual or gameplay check, run the game from the integration worktree with a dedicated `SIM_SAVE_DIR`. Use the commands in `rev` for reproducible preview and screenshot runs. Keep previews and local state tied to their worktree. Record any failed validation and its disposition.

Report what landed, the verification results, and any queued work. Push, open or edit a PR, rewrite published history, or retire worktrees only within the user's authorization. Use `prune-worktrees` for cleanup when requested.
