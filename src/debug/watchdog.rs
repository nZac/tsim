//! Memory watchdog. One thread samples the process footprint once a second.
//! At the hard limit it writes an `OutOfMemory` report and exits with code 3,
//! which turns a machine freeze into a report. It never touches the `Sim`: the
//! main thread and `Gpu` publish plain numbers into atomics that it reads.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::report::{CrashKind, MemoryStats};
use crate::sim::Counts;

/// 4 GiB, a user decision.
pub const HARD_LIMIT: u64 = 4 << 30;
/// Reserved up front so the report can be built when memory is gone.
const REPORT_BUFFER: usize = 256 * 1024;
/// Process exit code for the memory limit.
const EXIT_CODE: i32 = 3;

static GPU_BYTES: AtomicU64 = AtomicU64::new(0);
static VEHICLES: AtomicU32 = AtomicU32::new(0);
static STATIONS: AtomicU32 = AtomicU32::new(0);
static HOUSES: AtomicU32 = AtomicU32::new(0);
static ROADS: AtomicU32 = AtomicU32::new(0);
static NEWS: AtomicU32 = AtomicU32::new(0);

/// Publishes the entity counts for the memory breakdown. Once a second is enough.
#[allow(dead_code)] // called from Game::update (game lane)
pub fn publish_counts(c: Counts) {
    VEHICLES.store(c.vehicles, Relaxed);
    STATIONS.store(c.stations, Relaxed);
    HOUSES.store(c.houses, Relaxed);
    ROADS.store(c.roads, Relaxed);
    NEWS.store(c.news, Relaxed);
}

/// Publishes the bytes held in GPU buffers and textures.
#[allow(dead_code)] // called from render (render lane)
pub fn publish_gpu_buffer_bytes(bytes: u64) {
    GPU_BYTES.store(bytes, Relaxed);
}

fn stats(rss: u64, limit: u64) -> MemoryStats {
    MemoryStats {
        rss,
        limit,
        gpu_buffer_bytes: GPU_BYTES.load(Relaxed),
        counts: Counts {
            vehicles: VEHICLES.load(Relaxed),
            stations: STATIONS.load(Relaxed),
            houses: HOUSES.load(Relaxed),
            roads: ROADS.load(Relaxed),
            news: NEWS.load(Relaxed),
        },
    }
}

/// The pure decision: at or above the limit.
pub fn over_limit(rss: u64, limit: u64) -> bool {
    rss >= limit
}

/// Resident memory of this process in bytes, 0 if unknown. On macOS this is
/// `phys_footprint`, which counts compressed and Metal-backed pages: what stalls
/// the machine, and it can read higher than Activity Monitor's Memory column.
pub fn rss_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    {
        use mach2::kern_return::KERN_SUCCESS;
        use mach2::task::task_info;
        use mach2::task_info::{TASK_VM_INFO, task_info_t, task_vm_info};
        use mach2::traps::mach_task_self;
        let mut info = task_vm_info::default();
        let mut count = (size_of::<task_vm_info>() / size_of::<u32>()) as u32;
        // SAFETY: `info` is a valid, writable task_vm_info and `count` its size in words.
        let kr = unsafe {
            task_info(
                mach_task_self(),
                TASK_VM_INFO,
                (&raw mut info).cast::<i32>() as task_info_t,
                &mut count,
            )
        };
        if kr == KERN_SUCCESS {
            info.phys_footprint
        } else {
            0
        }
    }
    #[cfg(target_os = "linux")]
    {
        // VmRSS is in kB, so no page size is needed.
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                let kb = s.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
                kb.trim().trim_end_matches("kB").trim().parse::<u64>().ok()
            })
            .map_or(0, |kb| kb * 1024)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}

/// The loop, with every outside effect injected so tests never sleep or exit.
/// `wait` blocks until the next sample and returns false to stop. `on_over`
/// runs once, with the sampled value, and the loop ends after it.
pub fn watch(
    limit: u64,
    mut rss: impl FnMut() -> u64,
    mut wait: impl FnMut() -> bool,
    on_over: impl FnOnce(u64),
) {
    while wait() {
        let now = rss();
        if over_limit(now, limit) {
            on_over(now);
            return;
        }
    }
}

/// Whether this run gets a watchdog: not `--headless` or `--screenshot`, so
/// agent runs and CI cannot exit with code 3 by surprise.
pub fn should_start(args: &[String]) -> bool {
    !args
        .iter()
        .any(|a| a == "--headless" || a == "--screenshot")
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / (1u64 << 30) as f64
}

/// Writes the `OutOfMemory` report into `dir` using `buf` as the text buffer.
pub(super) fn report_over(
    dir: &std::path::Path,
    rss: u64,
    limit: u64,
    args: &str,
    buf: String,
) -> String {
    let message = // One fixed title so every memory exit groups into one Sentry issue.
    format!("OutOfMemory: {:.0} GiB limit", gib(limit));
    super::record(
        dir,
        CrashKind::OutOfMemory,
        &message,
        "(none: memory watchdog thread)",
        args,
        Some(&stats(rss, limit)),
        buf,
    )
}

/// Starts the watchdog thread. Call from `install`.
pub fn spawn(args: String) {
    let _ = std::thread::Builder::new()
        .name("memory-watchdog".into())
        .spawn(move || {
            let buf = String::with_capacity(REPORT_BUFFER);
            watch(
                HARD_LIMIT,
                rss_bytes,
                || {
                    std::thread::sleep(Duration::from_secs(1));
                    true
                },
                |rss| {
                    report_over(&super::dir(), rss, HARD_LIMIT, &args, buf);
                    std::process::exit(EXIT_CODE);
                },
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn the_limit_is_inclusive() {
        assert!(!over_limit(HARD_LIMIT - 1, HARD_LIMIT));
        assert!(over_limit(HARD_LIMIT, HARD_LIMIT));
        assert!(over_limit(HARD_LIMIT + 1, HARD_LIMIT));
    }

    #[test]
    fn below_the_limit_does_nothing() {
        let fired = Cell::new(0);
        let mut ticks = 0;
        watch(
            100,
            || 99,
            || {
                ticks += 1;
                ticks <= 5
            },
            |_| fired.set(fired.get() + 1),
        );
        assert_eq!(fired.get(), 0);
    }

    #[test]
    fn at_the_limit_it_fires_once_and_stops() {
        let samples = Cell::new(0);
        let fired = Cell::new(0);
        let seen = Cell::new(0);
        watch(
            100,
            || {
                samples.set(samples.get() + 1);
                [50, 100, 200][samples.get() - 1]
            },
            || true,
            |r| {
                fired.set(fired.get() + 1);
                seen.set(r);
            },
        );
        assert_eq!((fired.get(), seen.get(), samples.get()), (1, 100, 2));
    }

    #[test]
    fn the_exit_report_names_the_limit_and_memory() {
        let dir = std::env::temp_dir().join(format!("sim-watchdog-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        publish_counts(Counts {
            vehicles: 7,
            ..Counts::default()
        });
        let r = report_over(
            &dir,
            HARD_LIMIT + 5,
            HARD_LIMIT,
            "--x",
            String::with_capacity(REPORT_BUFFER),
        );
        assert!(
            r.contains("=== OUT OF MEMORY ===")
                && r.contains("=== ENV ===")
                && r.contains("=== MEMORY ===")
        );
        assert!(r.contains("OutOfMemory: 4 GiB limit"));
        let p = super::super::report::pending_in(&dir).expect("written");
        assert_eq!(p.kind, CrashKind::OutOfMemory);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rss_is_sane() {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let r = rss_bytes();
            assert!(r > 0 && r < 64 << 30, "rss {r}");
        }
    }

    #[test]
    fn headless_and_screenshot_skip_it() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(should_start(&a(&["sim"])));
        assert!(!should_start(&a(&["sim", "--headless"])));
        assert!(!should_start(&a(&["sim", "--screenshot", "x.png"])));
    }
}
