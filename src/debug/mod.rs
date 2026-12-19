//! Crash reports. A panic writes one text file with the message, a backtrace,
//! the last things the player did, and (in debug mode) a save taken just
//! before the last command, so a crash can be replayed from the file alone.
//!
//! Debug mode: `--debug` or `SIM_DEBUG=1`. Without it the report still has the
//! message, backtrace and action log; the snapshot costs a full save per command.

mod report;
mod upload;
mod watchdog;

pub use upload::{Consent, can_send, discard};

pub use watchdog::{publish_counts, publish_gpu_buffer_bytes};

#[allow(unused_imports)]
pub use report::save_in;
#[allow(unused_imports)]
pub use report::{CrashKind, EnvInfo, MemoryStats, Pending};

use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const KEEP: usize = 200;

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

static ENV: OnceLock<Mutex<EnvInfo>> = OnceLock::new();

fn env() -> &'static Mutex<EnvInfo> {
    ENV.get_or_init(|| Mutex::new(EnvInfo::capture()))
}

/// Records the GPU adapter for the report header. Called by `Gpu::new`.
#[allow(dead_code)]
pub fn set_gpu(name: impl Into<String>, backend: impl Into<String>) {
    if let Ok(mut e) = env().lock() {
        e.gpu_name = name.into();
        e.gpu_backend = backend.into();
    }
}

/// Builds a report from the current globals. `try_lock`: the crash may have
/// happened while one of these was held.
fn build(
    out: String,
    kind: CrashKind,
    message: &str,
    backtrace: &str,
    args: &str,
    memory: Option<&MemoryStats>,
) -> String {
    let env = env()
        .try_lock()
        .map_or_else(|_| EnvInfo::capture(), |e| e.clone());
    let log: Vec<String> = LOG
        .try_lock()
        .map(|l| l.iter().cloned().collect())
        .unwrap_or_default();
    let snap = SNAPSHOT.try_lock().ok();
    let save = snap
        .as_ref()
        .and_then(|s| s.as_ref())
        .map(|(w, t)| (w.as_str(), t.as_str()));
    report::build(
        out,
        kind,
        message,
        backtrace,
        args,
        enabled(),
        &env,
        memory,
        &log,
        save,
    )
}

/// Writes a report into `dir` and tells the player where it went. The hook and
/// `fatal` both end here; tests call it with a temp dir.
#[allow(clippy::too_many_arguments)]
fn record(
    dir: &Path,
    fatal: bool,
    kind: CrashKind,
    message: &str,
    backtrace: &str,
    args: &str,
    memory: Option<&MemoryStats>,
    buf: String,
) -> String {
    let report = build(buf, kind, message, backtrace, args, memory);
    match report::write_in(dir, &report) {
        Ok(path) => eprintln!(
            "\n{}: {}{}",
            if fatal {
                "sim crashed. Send this file"
            } else {
                "sim hit an error and kept running. Report saved"
            },
            path.display(),
            if enabled() {
                ""
            } else {
                "\n(run with --debug next time to include a save)"
            }
        ),
        Err(e) => eprintln!(
            "\nsim {}, and the report could not be written: {e}\n{report}",
            if fatal { "crashed" } else { "hit an error" }
        ),
    }
    report
}

/// Installs the panic hook. Call once, first thing in `main`.
pub fn install(args: &[String]) {
    set_enabled(args.iter().any(|a| a == "--debug") || std::env::var_os("SIM_DEBUG").is_some());
    env(); // capture OS and build now, not inside a panic
    prune();
    if watchdog::should_start(args) {
        watchdog::spawn(args.join(" "));
    }
    let args = args.join(" ");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        record(
            &dir(),
            true,
            CrashKind::Panic,
            &info.to_string(),
            &Backtrace::force_capture().to_string(),
            &args,
            None,
            String::new(),
        );
    }));
    if enabled() {
        eprintln!("debug mode: crash reports go to {}", dir().display());
    }
}

/// An unrecoverable setup failure (for example no GPU): writes a `GpuError`
/// report with the environment header and exits.
#[allow(dead_code)]
pub fn fatal(stage: &str, err: impl std::fmt::Display) -> ! {
    report(CrashKind::GpuError, &format!("{stage}: {err}"));
    std::process::exit(1)
}

/// Writes a report and carries on, for an error the game can survive (for
/// example the first uncaptured GPU error).
pub fn report(kind: CrashKind, message: &str) {
    let args = std::env::args().collect::<Vec<_>>().join(" ");
    record(
        &dir(),
        false,
        kind,
        message,
        &Backtrace::force_capture().to_string(),
        &args,
        None,
        String::new(),
    );
}

/// The newest report that has not been sent and not shown yet, if any.
pub fn pending_report() -> Option<Pending> {
    pending_report_in(&dir())
}

/// Like `pending_report`, for one directory. With consent `never` nothing is offered.
fn pending_report_in(dir: &Path) -> Option<Pending> {
    if upload::consent_in(dir) == Consent::Never {
        return None;
    }
    report::pending_in(dir)
}

/// Call once the dialog has shown a report, so NOT NOW does not bring it back
/// on every launch. The file stays until sent, deleted or pruned.
#[allow(dead_code)]
pub fn mark_shown(p: &Pending) {
    report::mark_shown(p);
}

/// Keeps the newest 10 reports and drops any older than 30 days. Call at start-up.
fn prune() {
    let month = std::time::Duration::from_secs(report::KEEP_DAYS * 24 * 3600);
    report::prune_in(
        &dir(),
        std::time::SystemTime::now(),
        report::KEEP_REPORTS,
        month,
    );
}

/// The player's crash report choice.
pub fn consent() -> Consent {
    upload::consent_in(&dir())
}

pub fn set_consent(c: Consent) -> std::io::Result<()> {
    upload::set_consent_in(&dir(), c)
}

/// Sends a report to Sentry after the player agreed. Returns the report id.
/// On success the file is renamed `.sent`. Not for use in a panic hook.
pub fn send(p: &Pending) -> Result<String, String> {
    upload::send(p)
}

/// With consent `always`, sends the newest report. None when nothing was sent
/// because consent is `ask` or `never`, or no report exists.
pub fn auto_send() -> Option<Result<String, String>> {
    upload::auto_send_in(&dir(), upload::send)
}

/// DELETE CRASH DATA: removes reports, keeps the consent choice and all saves.
pub fn delete_crash_data() {
    upload::delete_crash_data_in(&dir());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sim-debug-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_report_carries_the_log_and_the_save() {
        set_enabled(true);
        note("sell bus 7");
        snapshot("SellBus 7", || "SAVE TEXT".into());
        let r = build(
            String::new(),
            CrashKind::Panic,
            "boom",
            "frames",
            "--debug",
            None,
        );
        assert!(r.contains("boom") && r.contains("sell bus 7"));
        assert_eq!(save_in(&r), Some("SAVE TEXT\n"));
    }

    #[test]
    fn the_hook_writer_puts_env_in_the_report() {
        let dir = temp("hook");
        let r = record(
            &dir,
            true,
            CrashKind::Panic,
            "boom",
            "frames",
            "--x",
            None,
            String::new(),
        );
        assert!(r.contains("=== PANIC ===") && r.contains("=== ENV ==="));
        let p = report::pending_in(&dir).expect("report on disk");
        assert_eq!(p.kind, CrashKind::Panic);
        assert_eq!(p.summary, "boom");
        assert!(p.text.contains("build: ") && p.text.contains("arch: "));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_and_env_come_before_the_save() {
        let env = EnvInfo {
            gpu_name: "Test GPU".into(),
            gpu_backend: "Metal".into(),
            ..EnvInfo::capture()
        };
        let m = MemoryStats {
            rss: 5,
            limit: 4,
            ..Default::default()
        };
        let r = report::build(
            String::new(),
            CrashKind::OutOfMemory,
            "over",
            "bt",
            "",
            true,
            &env,
            Some(&m),
            &["a".to_string()],
            Some(("x", "SAVE")),
        );
        let at = |s: &str| r.find(s).unwrap_or_else(|| panic!("missing {s}"));
        assert!(at("=== ENV ===") < at("=== OUT OF MEMORY ==="));
        assert!(at("=== MEMORY ===") < at("=== SAVE"));
        assert!(r.contains("gpu: Test GPU") && r.contains("backend: Metal"));
    }

    #[test]
    fn an_old_format_report_still_parses() {
        let dir = temp("old");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("crash-1.txt"),
            include_str!("testdata/crash_v1.txt"),
        )
        .unwrap();
        std::fs::write(dir.join("crash-2.txt.sent"), "ignored").unwrap();
        let p = report::pending_in(&dir).expect("old report is found");
        assert_eq!(p.kind, CrashKind::Panic);
        assert!(p.summary.starts_with("panicked at src/game/tools/mod.rs"));
        assert_eq!(save_in(&p.text), Some("SAVE TEXT\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
