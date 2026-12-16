//! Keyboard and mouse handling.

use super::*;
use crate::sim::clock::SPEEDS;

impl Game {
    pub fn key_up(&mut self, key: Key) {
        self.held.remove(&key);
    }

    pub fn key_down(&mut self, key: Key) -> Command {
        self.held.insert(key);
        let mut cmd = Command::None;
        let mut next: Option<Screen> = None;
        let mut message: Option<String> = None;
        let mut open_settings = false;
        let mut close_settings = false;
        let mut settings_dirty = false;

        match &mut self.screen {
            Screen::Main { sel } => {
                nav(sel, MAIN_ITEMS.len(), key);
                if key == Key::Enter {
                    match *sel {
                        0 => next = Some(Screen::NewWorld(NewWorldOpts::new())),
                        1 => {
                            next = Some(Screen::Load {
                                sel: 0,
                                saves: save::list(),
                            })
                        }
                        2 => open_settings = true,
                        3 => cmd = Command::ToggleFullscreen,
                        _ => cmd = Command::Quit,
                    }
                }
            }
            Screen::Settings { sel, .. } => {
                nav(sel, SETTINGS_ROWS, key);
                let dir = match key {
                    Key::Left | Key::A => -1,
                    Key::Right | Key::D => 1,
                    _ => 0,
                };
                if *sel < FIELDS.len() && dir != 0 {
                    self.settings.nudge(*sel, dir);
                    settings_dirty = true;
                }
                match key {
                    Key::Escape => close_settings = true,
                    Key::Enter if *sel == FIELDS.len() => {
                        self.settings = Settings::default();
                        settings_dirty = true;
                    }
                    Key::Enter if *sel > FIELDS.len() => close_settings = true,
                    _ => {}
                }
            }
            Screen::NewWorld(o) => {
                nav(&mut o.sel, NEW_WORLD_ROWS, key);
                let generated = o.terrain == Terrain::Generated;
                match (key, o.sel) {
                    (Key::Escape, _) | (Key::Enter, 6) => next = Some(Screen::Main { sel: 0 }),
                    (Key::Left | Key::Right | Key::Enter, 0) => {
                        o.terrain = match o.terrain {
                            Terrain::Generated => Terrain::Flat,
                            Terrain::Flat => Terrain::Generated,
                        }
                    }
                    (Key::Left, 1) => o.size_step = o.size_step.saturating_sub(1),
                    (Key::Right, 1) => o.size_step = (o.size_step + 1).min(SIZES.len() - 1),
                    (Key::Left, 2) if generated => o.water_step = o.water_step.saturating_sub(1),
                    (Key::Right, 2) if generated => {
                        o.water_step = (o.water_step + 1).min(WATER_PCTS.len() - 1)
                    }
                    (Key::Enter, 3) if generated => o.seed = world::random_seed(),
                    (Key::Backspace, 3) if generated => o.seed >>= 4,
                    (Key::Left, 4) => o.rivals = o.rivals.saturating_sub(1),
                    (Key::Right, 4) => o.rivals = (o.rivals + 1).min(MAX_RIVALS),
                    (Key::Enter, 5) => {
                        let world = match o.terrain {
                            Terrain::Generated => {
                                World::generate(o.seed, o.size_step, o.water_step)
                            }
                            Terrain::Flat => World::flat_new(o.seed, o.size_step),
                        };
                        next = Some(Screen::Play(Session::new(world, o.rivals)));
                    }
                    _ => {}
                }
            }
            Screen::Load { sel, saves } => {
                nav(sel, saves.len().max(1), key);
                match key {
                    Key::Escape => next = Some(Screen::Main { sel: 1 }),
                    Key::Enter => {
                        if let Some(entry) = saves.get(*sel) {
                            match save::load(&entry.path) {
                                Ok(d) => {
                                    message = Some(format!("Loaded world {}", d.world.id_string()));
                                    next = Some(Screen::Play(Session::with_camera(
                                        d.world, d.camera, d.sim,
                                    )));
                                }
                                Err(e) => message = Some(format!("Load failed: {e}")),
                            }
                        }
                    }
                    _ => {}
                }
            }
            Screen::Play(s) => match &mut s.paused {
                Some(sel) => {
                    nav(sel, PAUSE_ITEMS.len(), key);
                    match key {
                        Key::Escape => s.paused = None,
                        Key::Enter => match *sel {
                            0 => s.paused = None,
                            1 => message = Some(save_session(s)),
                            2 => open_settings = true,
                            3 => next = Some(Screen::Main { sel: 0 }),
                            _ => cmd = Command::Quit,
                        },
                        _ => {}
                    }
                }
                None => match key {
                    Key::Escape if s.window.is_some() => s.window = None,
                    Key::Enter if matches!(s.window, Some(Window::Timetable(_))) => {
                        message = s.window_click(Click::Save)
                    }
                    Key::T => s.toggle_window(WindowKind::Timetable),
                    Key::V => s.toggle_window(WindowKind::Assets),
                    Key::Escape => {
                        if !s.tools.cancel() {
                            if s.selected.is_some() {
                                s.selected = None;
                            } else if s.finance_open {
                                s.finance_open = false;
                            } else {
                                s.paused = Some(0);
                            }
                        }
                    }
                    Key::Enter if s.tools.tool.def().enter.is_some() => {
                        message = s.tool_enter().flatten()
                    }
                    Key::N => {
                        if matches!(s.selected, Some(Selection::Vehicle(_))) {
                            message = s.do_action(Action::CloneBus);
                        }
                    }
                    Key::Delete => match s.selected {
                        Some(Selection::Vehicle(_)) => message = s.do_action(Action::SellBus),
                        Some(Selection::Station(_)) => message = s.do_action(Action::RemoveStop),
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
                    Key::Save => message = Some(save_session(s)),
                    Key::Space => s.clock.toggle_pause(),
                    Key::Comma => s.clock.slower(),
                    Key::Period => s.clock.faster(),
                    Key::C => s.finance_open = !s.finance_open,
                    Key::L => s.news_open = !s.news_open,
                    _ => {}
                },
            },
        }
        if open_settings {
            let prev = std::mem::replace(&mut self.screen, Screen::Main { sel: 0 });
            self.screen = Screen::Settings {
                sel: 0,
                back: Box::new(prev),
            };
        }
        if close_settings && let Screen::Settings { back, .. } = &mut self.screen {
            let prev = std::mem::replace(&mut **back, Screen::Main { sel: 0 });
            next = Some(prev);
        }
        if settings_dirty {
            self.settings_changed();
        }
        if let Some(n) = next {
            self.screen = n;
            self.held.clear();
        }
        if let Some(m) = message {
            self.say(m);
        }
        cmd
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
                .chain(WindowKind::ALL.map(UiButton::Window))
                .chain(
                    s.tools
                        .open_menu()
                        .into_iter()
                        .flat_map(|g| g.tools().into_iter().map(UiButton::Tool)),
                )
                .find(|&b| inside(l.rect(b), x, y))
        })
    }

    /// Whether the point is over a button or an open panel (so not over the world).
    pub(super) fn over_ui(&self, x: f32, y: f32) -> bool {
        let Screen::Play(s) = &self.screen else {
            return false;
        };
        let l = Layout::new(self.view_w, self.view_h, &self.settings);
        if self.button_at(x, y).is_some() || y < l.top_h() as f32 {
            return true;
        }
        if s.window.is_some() && inside(l.window_rect(), x, y) {
            return true;
        }
        if s.debug_open && x >= self.view_w - l.drawer_width() as f32 {
            return true;
        }
        if s.finance_open && inside(l.finance_rect(s.sim.companies.len()), x, y) {
            return true;
        }
        if let Some(r) = self.inspector_panel(s, &l)
            && inside(r, x, y)
        {
            return true;
        }
        if inside(l.toolbar_rect(), x, y) {
            return true;
        }
        if let Some(g) = s.tools.open_menu()
            && inside(l.menu_rect(g), x, y)
        {
            return true;
        }
        if self.news_at(s, &l, x, y).is_some() {
            return true;
        }
        if s.help_open {
            let (rx, ry, rw, rh) = l.help_rect();
            return x >= rx as f32
                && x < (rx + rw) as f32
                && y >= ry as f32
                && y < (ry + rh) as f32;
        }
        false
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
                    UiButton::Debug => s.debug_open = !s.debug_open,
                    UiButton::Help => s.help_open = !s.help_open,
                    UiButton::Speed(0) => s.clock.toggle_pause(),
                    UiButton::Speed(i) => s.clock.set_speed(i),
                    UiButton::Money => s.finance_open = !s.finance_open,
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
