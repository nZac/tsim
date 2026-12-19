//! The crash report: kinds, environment header, memory breakdown, text format and files.
//!
//! Format (old reports lack `kind:`, `=== ENV ===` and `=== MEMORY ===` and still parse):
//! header, `=== ENV ===`, `=== <KIND> ===`, `=== BACKTRACE ===`, `=== LAST ACTIONS ===`,
//! `=== MEMORY ===` (only when known), then `=== SAVE ... ===` last.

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

/// Entity counts for the memory breakdown. Local stand-in with the same fields as the
/// planned `sim::Counts`; swap to that type when `Sim::counts()` lands.
#[derive(Clone, Copy, Default, Debug)]
pub struct Counts {
    pub vehicles: u32,
    pub stations: u32,
    pub houses: u32,
    pub roads: u32,
    pub news: u32,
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
    let mut out = String::with_capacity(4096);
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
#[allow(dead_code)]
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

/// The newest unsent report in `dir` (`crash-*.txt`; `.sent` files are skipped).
pub fn pending_in(dir: &Path) -> Option<Pending> {
    let path = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "txt")
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("crash-"))
        })
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())?;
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
