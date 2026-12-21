# Transportation Sim skill glossary

| Term | Meaning |
| --- | --- |
| Main checkout | The primary checkout shown first by `git worktree list`. |
| Base | The branch or commit targeted by a plan, review, or integration branch. The default development branch is `main`. |
| Integration worktree | The worktree where the coordinator combines finished task branches. |
| Task worktree | One agent's checkout and branch, created from the integration branch. |
| Review worktree | An isolated checkout of the exact branch tip or PR commit under review. |
| Board | The coordinator's local record of the base, tasks, dependencies, ownership, worktrees and merged commits. |
| Headless run | Sim through `--headless`, with JSON lines on stdin/stdout and time advanced by explicit `wait` requests. |
| Preview | A graphical game run from a worktree with its own `SIM_SAVE_DIR`. |
| Design | The plan under `docs/ai/` or an external design explicitly supplied by the user. |
| Checks | `cargo test` and `cargo clippy -- -D warnings` match CI. Add focused gameplay, headless, save or visual evidence when relevant. |
