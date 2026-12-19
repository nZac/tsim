//! Sending a report to Sentry after consent, and the consent file.
//! Never runs inside the panic hook: a crash must not wait on the network.
//!
//! A build without `SENTRY_DSN` at compile time keeps every report local.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sentry::protocol::{Attachment, Context, Event, Exception, Frame, Level, Stacktrace};
use sentry::{Client, ClientOptions, Scope};

use super::report::{CrashKind, Pending};

/// The DSN baked in at compile time. CI passes an empty string when the secret
/// is missing; that counts as no DSN.
fn dsn() -> Option<&'static str> {
    option_env!("SENTRY_DSN").filter(|d| !d.is_empty())
}
const CONSENT_FILE: &str = "consent";
const FLUSH_WAIT: Duration = Duration::from_secs(10);

/// What the player chose for crash reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    /// Ask after each crash. The default.
    Ask,
    Always,
    Never,
}

impl Consent {
    fn word(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Always => "always",
            Self::Never => "never",
        }
    }
}

/// Reads `consent` in `dir`. Missing or unknown content means `Ask`.
pub fn consent_in(dir: &Path) -> Consent {
    match std::fs::read_to_string(dir.join(CONSENT_FILE))
        .as_deref()
        .map(str::trim)
    {
        Ok("always") => Consent::Always,
        Ok("never") => Consent::Never,
        _ => Consent::Ask,
    }
}

pub fn set_consent_in(dir: &Path, consent: Consent) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(CONSENT_FILE), consent.word())
}

/// Whether this build can send at all (it has a DSN). Without one the game can
/// skip the dialog or say the report stays on this computer.
#[allow(dead_code)] // game lane
pub fn can_send() -> bool {
    dsn().is_some()
}

/// The one place the Sentry options are built, so a test can check them.
pub fn client_options(dsn: Option<&str>, build_sha: &'static str) -> ClientOptions {
    let mut o = ClientOptions::default();
    o.dsn = dsn.and_then(|d| d.parse().ok());
    o.release = Some(build_sha.into());
    o.environment = Some(option_env!("SENTRY_ENVIRONMENT").unwrap_or("dev").into());
    o.send_default_pii = false;
    o.default_integrations = false;
    o.attach_stacktrace = false;
    o
}

/// `key: value` lines under a `=== NAME ===` heading, until the next heading.
fn section(text: &str, heading: &str) -> BTreeMap<String, String> {
    let Some((_, rest)) = text.split_once(heading) else {
        return BTreeMap::new();
    };
    rest.lines()
        .skip(1)
        .take_while(|l| !l.starts_with("==="))
        .filter_map(|l| l.split_once(": "))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Replaces the home directory with `~` so a username is not sent.
fn scrub(text: &str) -> String {
    match std::env::var("HOME").ok().filter(|h| h.len() > 1) {
        Some(home) => text.replace(&home, "~"),
        None => text.to_string(),
    }
}

/// Frames from the std backtrace text (`N: function` then `at file:line`), oldest first.
fn frames(backtrace: &str) -> Vec<Frame> {
    let mut out: Vec<Frame> = Vec::new();
    for line in backtrace.lines() {
        let t = line.trim();
        if let Some(loc) = t.strip_prefix("at ") {
            if let Some(f) = out.last_mut() {
                let mut parts = loc.rsplitn(3, ':');
                let (a, b, c) = (parts.next(), parts.next(), parts.next());
                match (c, b.and_then(|x| x.parse().ok()), a) {
                    (Some(file), Some(line), _) => {
                        f.filename = Some(file.into());
                        f.lineno = Some(line);
                    }
                    _ => f.filename = Some(loc.into()),
                }
            }
        } else if let Some((n, func)) = t.split_once(": ")
            && n.chars().all(|c| c.is_ascii_digit())
        {
            out.push(Frame {
                function: Some(func.into()),
                ..Default::default()
            });
        }
    }
    out.reverse();
    out
}

/// The Sentry event for a report: type and message, readable frames, tags from the
/// ENV section, the memory breakdown as context, and the report text attached.
pub fn build_event(p: &Pending, fallback_sha: &str) -> (Event<'static>, Attachment) {
    let text = scrub(&p.text);
    let env = section(&text, "=== ENV ===");
    let (name, heading) = match p.kind {
        CrashKind::Panic => ("Panic", "=== PANIC ==="),
        CrashKind::GpuError => ("GpuError", "=== GPU ERROR ==="),
        CrashKind::OutOfMemory => ("OutOfMemory", "=== OUT OF MEMORY ==="),
    };
    let backtrace = text.split_once("=== BACKTRACE ===").map_or("", |(_, r)| {
        r.split("=== LAST ACTIONS").next().unwrap_or("")
    });
    let mut event = Event {
        level: Level::Fatal,
        release: Some(
            env.get("build")
                .map_or(fallback_sha, String::as_str)
                .to_string()
                .into(),
        ),
        ..Default::default()
    };
    event.exception.values.push(Exception {
        ty: name.into(),
        value: Some(scrub(&p.summary)),
        stacktrace: Some(Stacktrace {
            frames: frames(backtrace),
            ..Default::default()
        }),
        ..Default::default()
    });
    let _ = heading;
    event.tags.insert("kind".into(), name.into());
    for (tag, key) in [
        ("os", "os"),
        ("arch", "arch"),
        ("gpu", "gpu"),
        ("backend", "backend"),
    ] {
        if let Some(v) = env.get(key).filter(|v| !v.is_empty()) {
            event.tags.insert(tag.into(), v.clone());
        }
    }
    let memory = section(&text, "=== MEMORY ===");
    if !memory.is_empty() {
        let map = memory
            .into_iter()
            .map(|(k, v)| (k, v.parse::<u64>().map_or_else(|_| v.into(), Into::into)))
            .collect();
        event.contexts.insert("memory".into(), Context::Other(map));
    }
    let attachment = Attachment {
        buffer: text.into_bytes(),
        filename: "crash-report.txt".into(),
        content_type: Some("text/plain".into()),
        ..Default::default()
    };
    (event, attachment)
}

/// Sends through a private client, so no global Sentry state exists. Returns the event id.
fn send_event(dsn: &str, p: &Pending) -> Result<String, String> {
    let sha = env!("SIM_BUILD_SHA");
    let client = Arc::new(Client::from_config(client_options(Some(dsn), sha)));
    if !client.is_enabled() {
        return Err("the Sentry DSN is not valid".into());
    }
    let (event, attachment) = build_event(p, sha);
    let mut scope = Scope::default();
    scope.add_attachment(attachment);
    let id = client.capture_event(event, Some(&scope));
    if client.flush(Some(FLUSH_WAIT)) {
        Ok(id.simple().to_string())
    } else {
        Err("could not reach the crash report server".into())
    }
}

/// Marks a report as sent by renaming `crash-N.txt` to `crash-N.txt.sent`.
fn mark_sent(path: &Path) -> std::io::Result<()> {
    let mut sent = path.as_os_str().to_owned();
    sent.push(".sent");
    std::fs::rename(path, PathBuf::from(sent))
}

/// Sends one report with `upload` and renames the file on success. The seam
/// that lets tests check the flow without the network.
pub fn send_with(
    p: &Pending,
    upload: impl FnOnce(&Pending) -> Result<String, String>,
) -> Result<String, String> {
    let id = upload(p)?;
    // The report did arrive; a failed rename only means it may be offered again.
    let _ = mark_sent(&p.path);
    Ok(id)
}

/// Sends a report to Sentry. Err holds a short reason for the player.
pub fn send(p: &Pending) -> Result<String, String> {
    let dsn = dsn().ok_or("this build keeps crash reports on this computer")?;
    send_with(p, |p| send_event(dsn, p))
}

/// With consent `Always`, sends the newest report in `dir`. Any other consent
/// leaves it alone and never calls `upload`.
pub fn auto_send_in(
    dir: &Path,
    upload: impl FnOnce(&Pending) -> Result<String, String>,
) -> Option<Result<String, String>> {
    if consent_in(dir) != Consent::Always {
        return None;
    }
    let p = super::report::pending_in(dir)?;
    Some(send_with(&p, upload))
}

/// Deletes one report, for NOT NOW followed by DISCARD.
#[allow(dead_code)] // game lane
pub fn discard(p: &Pending) {
    let _ = std::fs::remove_file(&p.path);
}

/// Deletes every report in `dir`, sent or not. Keeps the consent file and never
/// touches saves.
pub fn delete_crash_data_in(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.filter_map(Result::ok) {
        if e.file_name().to_string_lossy().starts_with("crash-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sim-upload-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_report(dir: &Path, kind: CrashKind, message: &str) -> Pending {
        let r = super::super::report::build(
            String::new(),
            kind,
            message,
            "   0: sim::main\n             at src/main.rs:10:5\n   1: std::rt::lang_start\n",
            "--x",
            true,
            &super::super::EnvInfo::capture(),
            Some(&super::super::MemoryStats {
                rss: 9,
                limit: 4,
                ..Default::default()
            }),
            &["sell bus".to_string()],
            None,
        );
        super::super::report::write_in(dir, &r).unwrap();
        super::super::report::pending_in(dir).unwrap()
    }

    #[test]
    fn consent_defaults_to_ask() {
        let dir = temp("consent");
        assert_eq!(consent_in(&dir), Consent::Ask);
        std::fs::write(dir.join("consent"), "banana").unwrap();
        assert_eq!(consent_in(&dir), Consent::Ask);
        for c in [Consent::Always, Consent::Never, Consent::Ask] {
            set_consent_in(&dir, c).unwrap();
            assert_eq!(consent_in(&dir), c);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_means_nothing_is_offered_or_sent() {
        let dir = temp("never");
        write_report(&dir, CrashKind::Panic, "boom");
        set_consent_in(&dir, Consent::Never).unwrap();
        let called = Cell::new(false);
        assert!(
            auto_send_in(&dir, |_| {
                called.set(true);
                Ok("x".into())
            })
            .is_none()
        );
        assert!(!called.get());
        assert!(super::super::pending_report_in(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ask_does_not_auto_send_and_always_does() {
        let dir = temp("always");
        write_report(&dir, CrashKind::Panic, "boom");
        assert!(auto_send_in(&dir, |_| Ok("x".into())).is_none());
        set_consent_in(&dir, Consent::Always).unwrap();
        let r = auto_send_in(&dir, |_| Ok("abc123".into()));
        assert_eq!(r, Some(Ok("abc123".into())));
        assert!(
            super::super::report::pending_in(&dir).is_none(),
            "renamed to .sent"
        );
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| {
            e.unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".txt.sent")
        }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_send_keeps_the_report() {
        let dir = temp("fail");
        let p = write_report(&dir, CrashKind::Panic, "boom");
        assert!(send_with(&p, |_| Err("offline".into())).is_err());
        assert!(super::super::report::pending_in(&dir).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_keeps_the_consent_and_removes_reports() {
        let dir = temp("delete");
        write_report(&dir, CrashKind::Panic, "boom");
        set_consent_in(&dir, Consent::Always).unwrap();
        delete_crash_data_in(&dir);
        assert!(super::super::report::pending_in(&dir).is_none());
        assert_eq!(consent_in(&dir), Consent::Always);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn options_never_send_pii_and_tag_the_release() {
        let o = client_options(Some("https://key@example.invalid/1"), "abc123");
        assert!(!o.send_default_pii);
        assert!(!o.default_integrations);
        assert_eq!(o.release.as_deref(), Some("abc123"));
        assert!(o.dsn.is_some());
        assert!(client_options(None, "abc123").dsn.is_none());
    }

    #[test]
    fn the_event_carries_tags_memory_and_frames() {
        let dir = temp("event");
        let p = write_report(&dir, CrashKind::OutOfMemory, "OutOfMemory: 4 GiB limit");
        let (e, a) = build_event(&p, "fallback");
        assert_eq!(e.exception.values[0].ty, "OutOfMemory");
        assert_eq!(
            e.exception.values[0].value.as_deref(),
            Some("OutOfMemory: 4 GiB limit")
        );
        assert_eq!(e.release.as_deref(), Some(env!("SIM_BUILD_SHA")));
        assert_eq!(e.tags.get("kind").map(String::as_str), Some("OutOfMemory"));
        assert!(e.tags.contains_key("arch"));
        assert!(e.contexts.contains_key("memory"));
        let frames = &e.exception.values[0].stacktrace.as_ref().unwrap().frames;
        assert_eq!(
            frames.last().unwrap().function.as_deref(),
            Some("sim::main")
        );
        assert_eq!(frames.last().unwrap().lineno, Some(10));
        assert!(
            String::from_utf8(a.buffer)
                .unwrap()
                .contains("=== OUT OF MEMORY ===")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_hold_no_secrets() {
        let dir = temp("secrets");
        let p = write_report(
            &dir,
            CrashKind::Panic,
            &format!(
                "panicked at {}/x.rs",
                std::env::var("HOME").unwrap_or_default()
            ),
        );
        let (e, a) = build_event(&p, "x");
        let sent = String::from_utf8(a.buffer).unwrap().to_lowercase();
        if let Ok(home) = std::env::var("HOME")
            && home.len() > 1
        {
            assert!(!sent.contains(&home.to_lowercase()), "home path leaked");
            assert!(!e.exception.values[0].value.clone().unwrap().contains(&home));
        }
        if let Some(dsn) = dsn() {
            assert!(!sent.contains(&dsn.to_lowercase()));
        }
        for banned in ["dsn", "token", "secret", "password"] {
            assert!(!sent.contains(banned), "found {banned}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
