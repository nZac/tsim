//! The crash report screen: shown on launch when the last run left a report,
//! and the state behind it (sending runs on a thread so the window stays alive).

use super::*;
use crate::debug::{self, Consent, CrashKind, Pending};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What a send call does; replaced in tests.
pub(super) type SendFn = fn(&Pending) -> Result<String, String>;

pub(super) struct CrashScreen {
    pub(super) report: Arc<Pending>,
    pub(super) sel: usize,
    pub(super) state: CrashState,
}

pub(super) enum CrashState {
    Choose,
    Sending(Receiver<Result<String, String>>),
    /// Sent; holds the report id.
    Sent(String),
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Send,
    Retry,
    NotNow,
    NeverAsk,
    Discard,
    Continue,
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            Self::Send => "SEND",
            Self::Retry => "RETRY",
            Self::NotNow => "NOT NOW",
            Self::NeverAsk => "NEVER ASK",
            Self::Discard => "DISCARD",
            Self::Continue => "CONTINUE",
        }
    }
}

impl CrashScreen {
    pub(super) fn new(report: Pending) -> Self {
        Self {
            report: Arc::new(report),
            sel: 0,
            state: CrashState::Choose,
        }
    }

    pub(super) fn choices(&self, can_send: bool) -> Vec<Choice> {
        use Choice::*;
        match self.state {
            CrashState::Choose if can_send => vec![Send, NotNow, NeverAsk, Discard],
            CrashState::Choose => vec![NotNow, NeverAsk, Discard],
            CrashState::Failed => vec![Retry, NotNow, NeverAsk, Discard],
            CrashState::Sent(_) => vec![Continue],
            CrashState::Sending(_) => vec![],
        }
    }

    /// Starts sending on a thread.
    fn start_send(&mut self, send: SendFn) {
        let (tx, rx) = channel();
        let report = self.report.clone();
        std::thread::spawn(move || {
            let _ = tx.send(send(&report));
        });
        self.state = CrashState::Sending(rx);
    }

    /// Picks up the result of a send in progress.
    pub(super) fn poll(&mut self) {
        let CrashState::Sending(rx) = &self.state else {
            return;
        };
        self.state = match rx.try_recv() {
            Ok(Ok(id)) => CrashState::Sent(id),
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => CrashState::Failed,
            Err(TryRecvError::Empty) => return,
        };
        self.sel = 0;
    }

    /// What the screen says about the report.
    pub(super) fn lines(&self, can_send: bool) -> Vec<String> {
        let what = match self.report.kind {
            CrashKind::OutOfMemory => {
                "THE GAME USED MORE THAN 4 GIB OF MEMORY AND STOPPED ITSELF".to_string()
            }
            CrashKind::GpuError => "THE GRAPHICS CARD REPORTED AN ERROR".to_string(),
            CrashKind::Panic => "THE GAME CRASHED LAST TIME".to_string(),
        };
        let mut summary = self.report.summary.to_uppercase();
        if summary.chars().count() > 70 {
            summary = summary.chars().take(69).collect::<String>() + "...";
        }
        let mut lines = vec![what, summary];
        match &self.state {
            CrashState::Choose if can_send => {
                lines.push("SENDING SHARES THE REPORT TEXT, ACTION LOG AND SYSTEM INFO".into())
            }
            CrashState::Choose => {
                lines.push("THIS BUILD CANNOT SEND REPORTS. IT STAYS ON THIS COMPUTER".into())
            }
            CrashState::Sending(_) => lines.push("SENDING...".into()),
            CrashState::Sent(id) => lines.push(format!("SENT. REPORT ID {id}")),
            CrashState::Failed => lines.push("COULD NOT SEND, SAVED ON THIS COMPUTER".into()),
        }
        lines
    }
}

impl Game {
    pub(super) fn draw_crash_report(&self, canvas: &mut Canvas, c: &CrashScreen) {
        let ui = (canvas.height / 400).max(1);
        let cx = canvas.width as i32 / 2;
        let line = (ui * 12) as i32;
        canvas.clear(BACKGROUND);
        canvas.text_centered(cx, canvas.height as i32 / 6, "CRASH REPORT", ui * 3, ACCENT);
        let lines = c.lines(self.can_send);
        let y0 = canvas.height as i32 / 3;
        for (i, l) in lines.iter().enumerate() {
            let color = if i == 0 { TEXT } else { DIM };
            canvas.text_centered(cx, y0 + i as i32 * line * 2, l, ui * 2, color);
        }
        let choices = c.choices(self.can_send);
        let labels: Vec<&str> = choices.iter().map(|c| c.label()).collect();
        menu(
            canvas,
            &labels,
            c.sel,
            y0 + lines.len() as i32 * line * 2 + line,
            ui,
        );
        let hint = match c.state {
            CrashState::Sending(_) => "PLEASE WAIT",
            CrashState::Sent(_) => "ENTER CONTINUE",
            _ => "UP/DOWN + ENTER   ESC NOT NOW",
        };
        canvas.text_centered(cx, canvas.height as i32 - line * 2, hint, ui, DIM);
    }
}

/// A key on the crash screen. `out.next` leaves the screen; `out.consent` asks
/// the game to store a new choice.
pub(super) fn crash_key(
    c: &mut CrashScreen,
    key: Key,
    can_send: bool,
    send: SendFn,
    out: &mut KeyOutcome,
) {
    let choices = c.choices(can_send);
    if choices.is_empty() {
        return; // sending: nothing to press
    }
    nav(&mut c.sel, choices.len(), key);
    let choice = match key {
        Key::Escape => match c.state {
            CrashState::Sent(_) => Choice::Continue,
            _ => Choice::NotNow,
        },
        Key::Enter => choices[c.sel.min(choices.len() - 1)],
        _ => return,
    };
    match choice {
        Choice::Send | Choice::Retry => c.start_send(send),
        Choice::NotNow | Choice::Continue => out.next = Some(Screen::Main { sel: 0 }),
        Choice::NeverAsk => {
            out.consent = Some(Consent::Never);
            out.next = Some(Screen::Main { sel: 0 });
        }
        Choice::Discard => {
            debug::discard(&c.report);
            out.next = Some(Screen::Main { sel: 0 });
        }
    }
}

/// What the game does at launch about a report left by the last run.
pub(super) struct Launch {
    pub(super) screen: Screen,
    pub(super) consent: Consent,
    /// A send started because consent is ALWAYS.
    pub(super) auto: Option<Receiver<Result<String, String>>>,
}

/// The dialog for a report. It marks the report shown, so the dialog comes
/// once per report; NOT NOW keeps the file.
pub(super) fn open(p: Pending) -> Screen {
    debug::mark_shown(&p);
    Screen::CrashReport(CrashScreen::new(p))
}

/// Tests never read or write the real crash folder.
pub(super) fn launch() -> Launch {
    if cfg!(test) {
        return Launch {
            screen: Screen::Main { sel: 0 },
            consent: Consent::Ask,
            auto: None,
        };
    }
    let consent = debug::consent();
    let mut auto = None;
    let screen = match (consent, debug::pending_report()) {
        (Consent::Always, Some(_)) if debug::can_send() => {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                if let Some(r) = debug::auto_send() {
                    let _ = tx.send(r);
                }
            });
            auto = Some(rx);
            Screen::Main { sel: 0 }
        }
        (Consent::Ask, Some(p)) => open(p),
        _ => Screen::Main { sel: 0 },
    };
    Launch {
        screen,
        consent,
        auto,
    }
}

/// The next consent in the Settings row: ASK, ALWAYS, NEVER, around.
pub(super) fn step_consent(c: Consent, dir: i32) -> Consent {
    let all = [Consent::Ask, Consent::Always, Consent::Never];
    let i = all.iter().position(|&x| x == c).unwrap_or(0) as i32;
    all[(i + dir).rem_euclid(3) as usize]
}

pub(super) fn consent_label(c: Consent) -> &'static str {
    match c {
        Consent::Ask => "ASK",
        Consent::Always => "ALWAYS",
        Consent::Never => "NEVER",
    }
}
