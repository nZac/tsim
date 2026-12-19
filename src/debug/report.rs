//! The crash report: kinds, environment header, memory breakdown, text format and files.
//!
//! Format (old reports lack `kind:`, `=== ENV ===` and `=== MEMORY ===` and still parse):
//! header, `=== ENV ===`, `=== <KIND> ===`, `=== BACKTRACE ===`, `=== LAST ACTIONS ===`,
//! `=== MEMORY ===` (only when known), then `=== SAVE ... ===` last.

use crate::sim::Counts;
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub const SAVE_MARK: &str = "=== SAVE (before the last command) ===";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashKind {
    Panic,
    GpuError,
    OutOfMemory,
}

impl CrashKind {
    fn name(self) -> &'static str {
        match self {
            Self::Panic => "Panic",
            Self::GpuError => "GpuError",
            Self::OutOfMemory => "OutOfMemory",
        }
    }

    fn section(self) -> &'static str {
        match self {
            Self::Panic => "=== PANIC ===",
            Self::GpuError => "=== GPU ERROR ===",
            Self::OutOfMemory => "=== OUT OF MEMORY ===",
        }
    }

    fn parse(text: &str) -> Self {
        text.lines()
            .find_map(|l| l.strip_prefix("kind: "))
            .map_or(Self::Panic, |k| match k.trim() {
                "GpuError" => Self::GpuError,
                "OutOfMemory" => Self::OutOfMemory,
                _ => Self::Panic,
            })
    }
}

/// What the machine and build are, captured at start. GPU fields are filled by `Gpu::new`.
#[derive(Clone, Debug)]
pub struct EnvInfo {
    pub build_sha: &'static str,
    pub os_version: String,
    pub arch: &'static str,
    pub gpu_name: String,
    pub gpu_backend: String,
}

impl EnvInfo {
    pub fn capture() -> Self {
        Self {
            build_sha: env!("SIM_BUILD_SHA"),
            os_version: os_version(),
            arch: std::env::consts::ARCH,
            gpu_name: String::new(),
            gpu_backend: String::new(),
        }
    }
}

fn os_version() -> String {
    if cfg!(target_os = "macos") {
        let run = |flag: &str| {
            std::process::Command::new("sw_vers")
                .arg(flag)
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default()
        };
        format!(
            "macOS {} ({})",
            run("-productVersion"),
            run("-buildVersion")
        )
    } else if cfg!(target_os = "linux") {
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                    .map(|v| v.trim_matches('"').to_string())
            })
            .unwrap_or_else(|| "linux".into())
    } else {
        std::env::consts::OS.into()
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct MemoryStats {
    pub rss: u64,
    pub limit: u64,
    pub gpu_buffer_bytes: u64,
    pub counts: Counts,
}

#[allow(clippy::too_many_arguments)]
/// Builds the report text. `save` is the debug-mode snapshot as (what, text).
pub fn build(
    mut out: String,
    kind: CrashKind,
    message: &str,
    backtrace: &str,
    args: &str,
    debug_on: bool,
    env: &EnvInfo,
    memory: Option<&MemoryStats>,
    log: &[String],
    save: Option<(&str, &str)>,
) -> String {
    out.clear();
    let _ = writeln!(out, "sim {} crash report", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        out,
        "{} {}, debug mode {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        if debug_on { "on" } else { "off" }
    );
    let _ = writeln!(out, "kind: {}\nargs: {args}\n", kind.name());
    let _ = writeln!(
        out,
        "=== ENV ===\nbuild: {}\nos: {}\narch: {}\ngpu: {}\nbackend: {}\n",
        env.build_sha, env.os_version, env.arch, env.gpu_name, env.gpu_backend
    );
    let _ = writeln!(
        out,
        "{}\n{message}\n\n=== BACKTRACE ===\n{backtrace}",
        kind.section()
    );
    let _ = writeln!(out, "=== LAST ACTIONS (oldest first) ===");
    for line in log {
        let _ = writeln!(out, "{line}");
    }
    if let Some(m) = memory {
        let c = m.counts;
        let _ = writeln!(
            out,
            "\n=== MEMORY ===\nrss: {}\nlimit: {}\ngpu_buffer_bytes: {}\nvehicles: {}\nstations: {}\nhouses: {}\nroads: {}\nnews: {}",
            m.rss, m.limit, m.gpu_buffer_bytes, c.vehicles, c.stations, c.houses, c.roads, c.news
        );
    }
    if let Some((what, save)) = save {
        let _ = writeln!(out, "\nsnapshot taken before: {what}\n{SAVE_MARK}\n{save}");
    }
    out
}

/// The save inside a crash report, to load it back.
#[allow(dead_code)]
pub fn save_in(report: &str) -> Option<&str> {
    report
        .split_once(SAVE_MARK)
        .map(|(_, s)| s.trim_start_matches('\n'))
}

/// Writes `crash-<unix>.txt` into `dir`.
pub fn write_in(dir: &Path, report: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut path = dir.join(format!("crash-{secs}.txt"));
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("crash-{secs}-{n}.txt"));
        n += 1;
    }
    std::fs::write(&path, report)?;
    Ok(path)
}

/// An unsent report found on disk.
#[derive(Debug)]
pub struct Pending {
    pub path: PathBuf,
    pub text: String,
    pub kind: CrashKind,
    /// First line of the panic, error or memory message.
    pub summary: String,
}

fn summarize(text: &str, kind: CrashKind) -> String {
    text.split_once(kind.section())
        .and_then(|(_, rest)| rest.lines().find(|l| !l.trim().is_empty()))
        .unwrap_or("")
        .trim()
        .to_string()
}

fn is_report(p: &Path) -> bool {
    let n = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    n.starts_with("crash-") && (n.ends_with(".txt") || n.ends_with(".txt.sent"))
}

/// The marker next to a report that says the dialog already showed it.
fn shown_marker(report: &Path) -> PathBuf {
    let mut m = report.as_os_str().to_owned();
    m.push(".shown");
    PathBuf::from(m)
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    p.metadata().and_then(|m| m.modified()).ok()
}

/// The newest unsent report that the launch dialog has not shown yet.
pub fn pending_in(dir: &Path) -> Option<Pending> {
    newest_unsent(dir, false)
}

/// The newest unsent report, shown or not (for sending under consent `always`).
pub fn newest_unsent(dir: &Path, include_shown: bool) -> Option<Pending> {
    let path = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt") && is_report(p))
        .filter(|p| include_shown || !shown_marker(p).exists())
        .max_by_key(|p| modified(p))?;
    let text = std::fs::read_to_string(&path).ok()?;
    let kind = CrashKind::parse(&text);
    let summary = summarize(&text, kind);
    Some(Pending {
        path,
        text,
        kind,
        summary,
    })
}

/// Remembers that the dialog showed this report, so it is not offered again.
/// The file stays on disk until sent, deleted or pruned.
pub fn mark_shown(p: &Pending) {
    let _ = std::fs::write(shown_marker(&p.path), "");
}

/// Reports kept at start-up, and how long.
pub const KEEP_REPORTS: usize = 10;
pub const KEEP_DAYS: u64 = 30;

/// Deletes reports (sent or not, shown or not) beyond the newest `keep`, and
/// any older than `max_age`, with their markers. Markers without a report go too.
pub fn prune_in(dir: &Path, now: std::time::SystemTime, keep: usize, max_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut reports: Vec<(PathBuf, Option<std::time::SystemTime>)> = Vec::new();
    for p in entries.filter_map(Result::ok).map(|e| e.path()) {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_report(&p) {
            reports.push((p.clone(), modified(&p)));
        } else if let Some(base) = name.strip_suffix(".shown")
            && !dir.join(base).exists()
        {
            let _ = std::fs::remove_file(&p);
        }
    }
    reports.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
    for (i, (p, t)) in reports.iter().enumerate() {
        let old = t.is_some_and(|t| now.duration_since(t).is_ok_and(|age| age > max_age));
        if i >= keep || old {
            let _ = std::fs::remove_file(p);
            let _ = std::fs::remove_file(shown_marker(p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sim-report-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn file(dir: &Path, name: &str, age_days: u64) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, "x").unwrap();
        let t = SystemTime::now()
            - Duration::from_secs(age_days * 86400 + 60 * (100 - age_days.min(99)));
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(t)
            .unwrap();
        p
    }

    #[test]
    fn a_shown_report_is_not_offered_again_but_stays() {
        let dir = temp("shown");
        let a = file(&dir, "crash-1.txt", 2);
        let b = file(&dir, "crash-2.txt", 1);
        let p = pending_in(&dir).unwrap();
        assert_eq!(p.path, b);
        mark_shown(&p);
        assert_eq!(
            pending_in(&dir).unwrap().path,
            a,
            "falls back to the older one"
        );
        mark_shown(&pending_in(&dir).unwrap());
        assert!(pending_in(&dir).is_none());
        assert!(a.exists() && b.exists());
        assert_eq!(newest_unsent(&dir, true).unwrap().path, b, "still sendable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markers_and_sent_files_are_not_reports() {
        let dir = temp("kinds");
        file(&dir, "crash-1.txt.sent", 1);
        file(&dir, "crash-1.txt.shown", 1);
        file(&dir, "consent", 1);
        assert!(pending_in(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pruning_keeps_the_newest_ten_and_thirty_days() {
        let dir = temp("prune");
        for i in 0..12 {
            file(&dir, &format!("crash-{i}.txt"), 0);
        }
        // Different ages so the order is known: crash-0 is the oldest of the fresh ones.
        let old = file(&dir, "crash-old.txt.sent", 31);
        let marker = file(&dir, "crash-old.txt.sent.shown", 31);
        let orphan = file(&dir, "crash-gone.txt.shown", 1);
        let consent = file(&dir, "consent", 90);
        prune_in(
            &dir,
            SystemTime::now(),
            KEEP_REPORTS,
            Duration::from_secs(KEEP_DAYS * 86400),
        );
        let left = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| is_report(&e.path()))
            .count();
        assert_eq!(left, 10);
        assert!(!old.exists() && !marker.exists() && !orphan.exists());
        assert!(consent.exists(), "consent is never pruned");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
