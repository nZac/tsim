# Transportation Sim

A transportation simulation game, built in Rust from first principles.

- [Goals](docs/human/goals.md) · [Master plan](docs/human/master-plan.md)
- [How to play](wiki/how-to-play.md) · [Developer guide](docs/ai/dev-guide.md)

```
mise install
cargo run --release
```

## Crash reports

If the game crashes, it writes a report to a `crashes` folder inside the save
folder, and the next launch offers to send it. Nothing is sent without your
choice, and a build without a report server never sends anything. A report holds
the error and backtrace, the last actions you took (up to 200 lines, plus the
command line), your OS, CPU and graphics card, the build, and for a memory
stop a breakdown of memory use and counts. Started with `--debug`, it also
holds a save of your world. The home folder is replaced with `~` before sending.

The save folder is `~/Library/Application Support/sim` on macOS and
`$XDG_DATA_HOME/sim` (default `~/.local/share/sim`) on Linux; the reports are in
its `crashes` folder. `SIM_SAVE_DIR` moves both.

To stop it, set CRASH REPORTS to NEVER in Settings (or choose NEVER ASK in the
crash dialog). Reports are still written locally but never offered or sent.
DELETE CRASH DATA in Settings removes every report and keeps your saves.
