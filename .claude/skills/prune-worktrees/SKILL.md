---
name: prune-worktrees
description: Survey Transportation Sim worktrees, identify finished or abandoned checkouts, and remove the worktrees and local branches the user approves.
---

# Prune worktrees

Use the [shared glossary](../../../.claude/skills/GLOSSARY.md). Run `git worktree list --porcelain` from the repo and keep the main checkout. Check each linked worktree's branch, last commit, status including untracked files, and any active game, build, editor, or agent you can identify. Inspect ignored files before removal if they may include local saves or other work. Check the coordinator's board if one exists.

Use a known current main ref or the actual integration target. Use `git log --oneline <base>..HEAD` to see unique commits and GitHub PR metadata when available to recognize squash merges. Keep worktrees with local changes, active work, open PRs, or unknown status. Mark clean worktrees whose changes landed as removal candidates. Surface older unmerged work separately with the commits at risk, using 14 days when no age is given. Treat a missing checkout as stale Git metadata.

Show a short table of path, branch, status, PR if known, and recommendation. Get approval for the paths and branches to remove unless the request already identified them. Keep active task worktrees with their integration session until their work has been merged or the session has been explicitly retired.

Run `git worktree remove <path>` for each approved checkout, task worktrees first. If Git refuses, inspect the cause before any force removal. Delete an approved local branch with `git branch -d`. If that refuses, preserve the branch unless its changes are independently verified as merged or the user authorized discarding them, and get any required approval for force deletion. Preview stale registration cleanup with `git worktree prune --dry-run --verbose` before pruning. Archive the board for a retired integration session if it exists and report what remains.
