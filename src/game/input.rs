//! Keyboard and mouse handling.

use super::*;
use crate::sim::clock::SPEEDS;

impl Game {
    pub fn key_up(&mut self, key: Key) {
        self.held.remove(&key);
    }

    pub fn key_down(&mut self, key: Key) -> Command {
        self.held.insert(key);
        let mut out = KeyOutcome::new();

        match &mut self.screen {
            Screen::Main { sel } => main_key(sel, key, &mut out),
            Screen::CrashReport(c) => crash_key(c, key, self.can_send, self.send, &mut out),
            Screen::Settings { sel, .. } => settings_key(sel, key, &mut self.settings, &mut out),
            Screen::NewWorld(o) => new_world_key(o, key, &mut out),
            Screen::Load { sel, saves } => load_key(sel, saves, key, &mut out),
            Screen::Play(s) => match &mut s.paused {
                Some(sel) => {
                    nav(sel, PAUSE_ITEMS.len(), key);
                    match key {
                        Key::Escape => s.paused = None,
                        Key::Enter => match *sel {
                            0 => s.paused = None,
                            1 => out.message = Some(save_session(s)),
                            2 => out.open_settings = true,
                            3 => out.next = Some(Screen::Main { sel: 0 }),
                            _ => out.cmd = Command::Quit,
                        },
                        _ => {}
                    }
                }
                None => match key {
                    Key::Escape if s.window.is_some() => s.window = None,
                    Key::Enter if matches!(s.window, Some(Window::Timetable(_))) => {
                        out.message = s.window_click(Click::Save)
                    }
                    k if let Some(w) = WindowKind::for_key(k) => s.toggle_window(w),
                    Key::Escape => {
                        if !s.tools.cancel() {
                            if s.selected.is_some() {
                                s.selected = None;
                            } else if s.panels.finance {
                                s.panels.finance = false;
                            } else {
                                s.paused = Some(0);
                            }
                        }
                    }
                    Key::Enter if s.tools.tool.def().enter.is_some() => {
                        out.message = s.tool_enter().flatten()
                    }
                    Key::N => {
                        if matches!(s.selected, Some(Selection::Vehicle(_))) {
                            out.message = s.do_action(Action::CloneBus);
                        }
                    }
                    Key::Delete => match s.selected {
                        Some(Selection::Vehicle(_)) => out.message = s.do_action(Action::SellBus),
                        Some(Selection::Station(_)) => {
                            out.message = s.do_action(Action::RemoveStop)
                        }
                        _ => {}
                    },
                    Key::Tool(n) => {
                        if let Some(g) = Group::all().nth(n.wrapping_sub(1)) {
                            s.tools.pick_group(g);
                        }
                    }
                    Key::Q => s.camera.rotate(-1),
                    Key::E => s.camera.rotate(1),
                    Key::Plus => s.camera.zoom_by(1.25),
                    Key::Minus => s.camera.zoom_by(0.8),
                    Key::Save => out.message = Some(save_session(s)),
                    Key::Space => s.clock.toggle_pause(),
                    Key::Comma => s.clock.slower(),
                    Key::Period => s.clock.faster(),
                    Key::C => s.panels.finance = !s.panels.finance,
                    Key::L => s.panels.news = !s.panels.news,
                    _ => {}
                },
            },
        }
        let confirmed = std::mem::take(&mut self.confirm_delete);
        if out.delete_crash {
            if confirmed {
                if self.persist {
                    debug::delete_crash_data();
                }
                out.message = Some("CRASH DATA DELETED".into());
            } else {
                self.confirm_delete = true;
            }
        }
        if out.consent_step != 0 {
            out.consent = Some(step_consent(self.consent, out.consent_step));
        }
        if let Some(c) = out.consent {
            self.consent = c;
            if self.persist
                && let Err(e) = debug::set_consent(c)
            {
                out.message = Some(format!("COULD NOT SAVE CHOICE: {e}"));
            }
        }
        if out.open_settings {
            let prev = std::mem::replace(&mut self.screen, Screen::Main { sel: 0 });
            self.screen = Screen::Settings {
                sel: 0,
                back: Box::new(prev),
            };
        }
        if out.close_settings
            && let Screen::Settings { back, .. } = &mut self.screen
        {
            let prev = std::mem::replace(&mut **back, Screen::Main { sel: 0 });
            out.next = Some(prev);
        }
        if out.settings_dirty {
            self.settings_changed();
        }
        if let Some(n) = out.next {
            self.screen = n;
            self.held.clear();
        }
        if let Some(m) = out.message {
            self.say(m);
        }
        out.cmd
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        self.mouse_in = true;
        for (from, moved) in [&mut self.right_down, &mut self.left_down]
            .into_iter()
            .flatten()
        {
            if (x - from.0).abs() > 4.0 || (y - from.1).abs() > 4.0 {
                *moved = true;
            }
        }
        if let (Some(from), Screen::Play(s)) = (self.drag_from, &mut self.screen) {
            if s.paused.is_none() {
                let (dx, dy) = (x - from.0, y - from.1);
                // Grab-the-ground panning: the world follows the cursor.
                let tpp = s.camera.tiles_per_pixel(self.view_h);
                let down = -dy * tpp / s.camera.pitch.sin();
                s.camera.pan_screen(-dx * tpp, down);
                s.camera.clamp_to(s.world.size);
            }
            self.drag_from = Some((x, y));
        }
    }

    pub fn mouse_left(&mut self) {
        self.mouse_in = false;
    }

    /// The round button under the point, if a world is open and not paused.
    pub(super) fn button_at(&self, x: f32, y: f32) -> Option<UiButton> {
        let Screen::Play(s) = &self.screen else {
            return None;
        };
        if s.paused.is_some() {
            return None;
        }
        let l = Layout::new(self.view_w, self.view_h, &self.settings);
        let round = [UiButton::Debug, UiButton::Help].into_iter().find(|&b| {
            let (cx, cy) = l.center(b);
            let (dx, dy) = (x - cx as f32, y - cy as f32);
            let r = l.radius as f32;
            dx * dx + dy * dy <= r * r
        });
        if let Some(sheet) = s.sheet(&l)
            && inside(sheet.rect, x, y)
        {
            return sheet.click_at(x, y).map(UiButton::Click);
        }
        if let Some(a) = self.action_at(s, &l, x, y) {
            return Some(UiButton::Action(a));
        }
        round.or_else(|| {
            (0..SPEEDS.len())
                .map(UiButton::Speed)
                .chain([UiButton::Money])
                .chain(Group::all().map(UiButton::Group))
                .chain(WindowKind::all().map(UiButton::Window))
                .chain(
                    s.tools
                        .open_menu()
                        .into_iter()
                        .flat_map(|g| g.tools().into_iter().map(UiButton::Tool)),
                )
                .find(|&b| inside(l.rect(b), x, y))
        })
    }

    pub fn mouse_button(&mut self, pressed: bool) {
        if !pressed {
            self.drag_from = None;
            if let Some((_, false)) = self.left_down.take()
                && let Screen::Play(s) = &mut self.screen
                && s.paused.is_none()
            {
                s.select_at_hover();
            }
            if let Screen::Play(s) = &mut self.screen
                && let Some(msg) = s.tool_release()
            {
                self.say(msg);
            }
            return;
        }
        let (x, y) = self.mouse;
        if let Some(b) = self.button_at(x, y) {
            if let Screen::Play(s) = &mut self.screen {
                match b {
                    UiButton::Debug => s.panels.debug = !s.panels.debug,
                    UiButton::Help => s.panels.help = !s.panels.help,
                    UiButton::Speed(0) => s.clock.toggle_pause(),
                    UiButton::Speed(i) => s.clock.set_speed(i),
                    UiButton::Money => s.panels.finance = !s.panels.finance,
                    UiButton::Group(g) => s.tools.pick_group(g),
                    UiButton::Tool(t) => s.tools.select(t),
                    UiButton::Action(a) => {
                        if let Some(msg) = s.do_action(a) {
                            self.status = Some((msg, 3.0));
                        }
                    }
                    UiButton::Window(k) => s.toggle_window(k),
                    UiButton::Click(c) => {
                        if let Some(msg) = s.window_click(c) {
                            self.status = Some((msg, 3.0));
                        }
                    }
                }
            }
            return;
        }
        if let Screen::Play(s) = &self.screen {
            let l = Layout::new(self.view_w, self.view_h, &self.settings);
            if let Some(Some(tile)) = self.news_at(s, &l, x, y)
                && let Screen::Play(s) = &mut self.screen
            {
                s.jump_to(tile);
                return;
            }
        }
        if self.over_ui(x, y) {
            return;
        }
        if let Screen::Play(s) = &mut self.screen
            && s.paused.is_none()
            && s.tools.tool != Tool::Inspect
        {
            s.tool_press();
            return;
        }
        self.drag_from = Some((x, y));
        self.left_down = Some(((x, y), false));
    }

    /// The right button: drag to pan; click (without moving) to cancel what the
    /// tool is doing, or put the tool away.
    pub fn mouse_right(&mut self, pressed: bool) {
        if pressed {
            if !self.over_ui(self.mouse.0, self.mouse.1) {
                self.right_down = Some((self.mouse, false));
                self.drag_from = Some(self.mouse);
            }
            return;
        }
        self.drag_from = None;
        if let Some((_, false)) = self.right_down.take()
            && let Screen::Play(s) = &mut self.screen
            && s.paused.is_none()
        {
            s.tools.cancel();
        }
    }

    pub fn scroll(&mut self, lines: f32) {
        let l = Layout::new(self.view_w, self.view_h, &self.settings);
        let (mx, my) = self.mouse;
        if let Screen::Play(s) = &mut self.screen
            && s.paused.is_none()
            && !s.scroll_window(&l, mx, my, lines)
        {
            s.camera.zoom_by(1.1f32.powf(lines));
        }
    }
}

/// Whether a point is inside a rectangle `(x, y, w, h)`.
pub(super) fn inside(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 as f32 && x < (r.0 + r.2) as f32 && y >= r.1 as f32 && y < (r.1 + r.3) as f32
}

pub(super) fn nav(sel: &mut usize, len: usize, key: Key) {
    match key {
        Key::Up | Key::W => *sel = (*sel + len - 1) % len,
        Key::Down | Key::S => *sel = (*sel + 1) % len,
        _ => {}
    }
}
