//! Crash reports. A panic writes one text file with the message, a backtrace,
//! the last things the player did, and (in debug mode) a save taken just
//! before the last command, so a crash can be replayed from the file alone.
//!
//! Debug mode: `--debug` or `SIM_DEBUG=1`. Without it the report still has the
//! message, backtrace and action log; the snapshot costs a full save per command.

use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const KEEP: usize = 200;
const SAVE_MARK: &str = "=== SAVE (before the last command) ===";

static ENABLED: AtomicBool = AtomicBool::new(false);
static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static SNAPSHOT: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Whether debug mode is on.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Turns debug mode on or off.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Where crash reports go: `crashes/` next to the saves.
pub fn dir() -> PathBuf {
    crate::save::dir().join("crashes")
}

/// Remembers something that happened, for the next crash report.
pub fn note(line: impl Into<String>) {
    if let Ok(mut log) = LOG.lock() {
        if log.len() == KEEP {
            log.pop_front();
        }
        log.push_back(line.into());
    }
}

/// Keeps a save as it was just before `what`. Only in debug mode; `encode`
/// is not called otherwise.
pub fn snapshot(what: impl Into<String>, encode: impl FnOnce() -> String) {
    if enabled()
        && let Ok(mut s) = SNAPSHOT.lock()
    {
        *s = Some((what.into(), encode()));
    }
}

/// Installs the panic hook. Call once, first thing in `main`.
pub fn install(args: &[String]) {
    set_enabled(args.iter().any(|a| a == "--debug") || std::env::var_os("SIM_DEBUG").is_some());
    let args = args.join(" ");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        let report = report(&info.to_string(), &Backtrace::force_capture().to_string(), &args);
        match write(&report) {
            Ok(path) => eprintln!(
                "\nsim crashed. Send this file: {}{}",
                path.display(),
                if enabled() {
                    ""
                } else {
                    "\n(run with --debug next time to include a save)"
                }
            ),
            Err(e) => eprintln!("\nsim crashed, and the report could not be written: {e}\n{report}"),
        }
    }));
    if enabled() {
        eprintln!("debug mode: crash reports go to {}", dir().display());
    }
}

fn report(panic: &str, backtrace: &str, args: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "sim {} crash report", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        out,
        "{} {}, debug mode {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        if enabled() { "on" } else { "off" }
    );
    let _ = writeln!(out, "args: {args}\n\n=== PANIC ===\n{panic}\n\n=== BACKTRACE ===\n{backtrace}");
    let _ = writeln!(out, "=== LAST ACTIONS (oldest first) ===");
    // try_lock: the panic may have happened while one of these was held.
    if let Ok(log) = LOG.try_lock() {
        for line in log.iter() {
            let _ = writeln!(out, "{line}");
        }
    }
    if let Ok(s) = SNAPSHOT.try_lock()
        && let Some((what, save)) = s.as_ref()
    {
        let _ = writeln!(out, "\nsnapshot taken before: {what}\n{SAVE_MARK}\n{save}");
    }
    out
}

fn write(report: &str) -> std::io::Result<PathBuf> {
    let dir = dir();
    std::fs::create_dir_all(&dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let path = dir.join(format!("crash-{secs}.txt"));
    std::fs::write(&path, report)?;
    Ok(path)
}

/// The save inside a crash report, to load it back.
#[allow(dead_code)]
pub fn save_in(report: &str) -> Option<&str> {
    report.split_once(SAVE_MARK).map(|(_, s)| s.trim_start_matches('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_carries_the_log_and_the_save() {
        set_enabled(true);
        note("sell bus 7");
        snapshot("SellBus 7", || "SAVE TEXT".into());
        let r = report("boom", "frames", "--debug");
        assert!(r.contains("boom") && r.contains("sell bus 7"));
        assert_eq!(save_in(&r), Some("SAVE TEXT\n"));
    }
}
