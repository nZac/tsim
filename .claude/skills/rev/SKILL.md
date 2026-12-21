---
name: rev
description: Review a Transportation Sim PR or branch in an isolated worktree and run relevant checks or a local gameplay preview.
---

# Review a PR or branch

Use the [shared glossary](../../../.claude/skills/GLOSSARY.md). Resolve the head to a commit. For a GitHub PR use its actual base and head, including forks. For a local branch default to `main` unless its target is known. Create a detached review worktree at the head, or reuse an existing checkout only if it is clean and already at the requested commit. Compare `<base>...HEAD` from there and read call sites and tests around the change.

For gameplay or graphics, provide the preview command early. To launch the game in the review worktree, set `SIM_SAVE_DIR` to an isolated directory so settings, saves, and crash data are separate. Use a fresh world or a copy of any save supplied for review. A repeatable baseline is `cargo run --release -- --new-world --seed 1234 --size 0`. For visual evidence add `--screenshot <absolute-png-path>` and inspect the image. For sim-only behavior use the [headless protocol](../../../docs/ai/agent-protocol.md) when it can drive the affected path. Report display or GPU limitations if they prevent visual verification.

Review behavior and regression risk, including deterministic ticks, command validation, save and protocol compatibility, rendering cost, and UI feedback where the diff touches them. Run the checks relevant to the change, using `cargo test` and `cargo clippy -- -D warnings` as the CI baseline. If review scope calls for parallel reviewers and delegation is authorized, give each reviewer a distinct area and the exact worktree and diff.

Return deduplicated findings in severity order with file and line, the affected scenario, and why it matters. State what was tested and any verification gap. Keep review edits, PR comments, and cleanup subject to the user's requested scope.
