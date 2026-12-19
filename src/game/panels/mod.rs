//! The in-world UI as a list of panels drawn bottom to top. Each entry in
//! `PANELS` draws itself, says what its picture depends on (its redraw key)
//! and what part of the screen it covers. `Game::ui_state` hashes every
//! panel's key from the same list that draws them, so a new panel can't be
//! drawn without saying when it changes.
//!
//! To add a panel: write a `PanelDef` (here as `my_panel.rs`, or next to the
//! code it shows) and add it to `PANELS` where it should stack. If it can be
//! opened and closed, add its flag to `Panels`.

use super::*;
use std::collections::hash_map::DefaultHasher;

mod debug;
mod finance;
mod help;

/// Which panels are open.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub(super) struct Panels {
    /// The debug drawer on the right.
    pub(super) debug: bool,
    /// The keyboard-shortcuts tooltip.
    pub(super) help: bool,
    /// The finances panel (C).
    pub(super) finance: bool,
    /// The news panel (L).
    pub(super) news: bool,
}

/// How a frame of the in-world UI is being drawn.
pub(super) struct Ctx {
    /// Panel background opacity (the setting), 0..255.
    pub(super) alpha: u8,
    /// The settings page is drawing it behind itself: the debug drawer and help
    /// show open, and nothing that follows the mouse is drawn.
    pub(super) preview: bool,
}

/// One layer of the in-world UI.
pub(super) struct PanelDef {
    /// Draws it, if it is showing.
    pub(super) draw: fn(&Game, &mut Canvas, &Session, &Layout, &Ctx),
    /// Hashes everything its picture depends on, beyond the shared state in
    /// `Game::ui_state` (screen, status, settings, hover, the button under the
    /// mouse).
    pub(super) redraw_key: fn(&Game, &Session, &mut DefaultHasher),
    /// Whether a screen point is over it, so not over the world.
    pub(super) covers: fn(&Game, &Session, &Layout, f32, f32) -> bool,
}

/// For panels that never block the mouse.
pub(super) fn never(_: &Game, _: &Session, _: &Layout, _: f32, _: f32) -> bool {
    false
}

/// The in-world UI, bottom to top.
pub(super) static PANELS: &[PanelDef] = &[
    labels::LABELS,
    labels::POPUPS,
    inspect::INSPECTOR,
    hud::TOP_BAR,
    hud::TOOLBAR,
    hud::CURSOR_TIP,
    finance::FINANCE,
    news::NEWS,
    windows::WINDOW,
    news::BANKRUPT,
    debug::DEBUG,
    help::HELP,
    hud::CORNER_BUTTONS,
];

impl Game {
    /// Whether the point is over a button or an open panel (so not over the world).
    pub(super) fn over_ui(&self, x: f32, y: f32) -> bool {
        let Screen::Play(s) = &self.screen else {
            return false;
        };
        if self.button_at(x, y).is_some() {
            return true;
        }
        let l = Layout::new(self.view_w, self.view_h, &self.settings);
        PANELS.iter().any(|p| (p.covers)(self, s, &l, x, y))
    }

    /// A hash of everything `draw` depends on, so callers can skip redrawing an
    /// unchanged UI. Panels add their own parts through `PanelDef::redraw_key`.
    pub fn ui_state(&self) -> u64 {
        let mut h = DefaultHasher::new();
        match &self.screen {
            Screen::Main { sel } => (0u8, *sel).hash(&mut h),
            Screen::NewWorld(o) => (
                3u8,
                o.sel,
                o.terrain == Terrain::Flat,
                o.size_step,
                o.water_step,
                o.seed,
                o.rivals,
            )
                .hash(&mut h),
            Screen::Load { sel, saves } => {
                (1u8, *sel).hash(&mut h);
                for e in saves.iter().take(12) {
                    e.id.hash(&mut h);
                }
            }
            Screen::Settings { sel, back } => {
                (4u8, *sel, matches!(**back, Screen::Play(_))).hash(&mut h);
                (self.consent as u8, self.confirm_delete).hash(&mut h);
            }
            Screen::CrashReport(c) => {
                let state = match &c.state {
                    CrashState::Choose => 0u8,
                    CrashState::Sending(_) => 1,
                    CrashState::Sent(_) => 2,
                    CrashState::Failed => 3,
                };
                (5u8, c.sel, state).hash(&mut h)
            }
            Screen::Play(s) => {
                (2u8, s.paused).hash(&mut h);
                self.button_at(self.mouse.0, self.mouse.1).hash(&mut h);
            }
        }
        self.status.as_ref().map(|(m, _)| m).hash(&mut h);
        self.fps.hash(&mut h);
        self.settings.hash(&mut h);
        if let Some(s) = self.session() {
            (s.world.id, s.hover).hash(&mut h);
            for p in PANELS {
                (p.redraw_key)(self, s, &mut h);
            }
        }
        h.finish()
    }
}
