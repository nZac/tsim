//! Game state and logic, independent of the windowing layer so it can be tested headless.

use crate::camera::Camera;
use crate::font;
use crate::gfx::{Canvas, shade};
use crate::icons::Icon;
use crate::save::{self, SaveData, SaveEntry};
use crate::settings::{self, FIELDS, Settings};
use crate::world::{self, DEFAULT_SIZE_STEP, DEFAULT_WATER_STEP, SIZES, WATER_PCTS, World};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    W,
    A,
    S,
    D,
    Q,
    E,
    Plus,
    Minus,
    PitchUp,
    PitchDown,
    Enter,
    Escape,
    Backspace,
    Save,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    None,
    Quit,
    ToggleFullscreen,
}

struct Session {
    world: World,
    camera: Camera,
    /// `Some(selection)` while the pause menu is open.
    paused: Option<usize>,
    /// The tile under the mouse cursor, if any.
    hover: Option<(u32, u32)>,
    /// The debug drawer on the right is open.
    debug_open: bool,
    /// The keyboard-shortcuts tooltip is open.
    help_open: bool,
}

impl Session {
    /// Opens a world with the camera centred on it.
    fn new(world: World) -> Self {
        let mut camera = Camera::centered(world.size);
        camera.zoom = 0.4; // start far enough out to see the shape of the land
        (camera.x, camera.y) = world.land_near_centre();
        Self::with_camera(world, camera)
    }

    fn with_camera(world: World, mut camera: Camera) -> Self {
        camera.focus_y = world.height_at(camera.x, camera.y).max(world.sea_level);
        Self {
            world,
            camera,
            paused: None,
            hover: None,
            debug_open: false,
            help_open: false,
        }
    }
}

/// Choices on the new-world screen.
struct NewWorldOpts {
    sel: usize,
    size_step: usize,
    water_step: usize,
    seed: u64,
}

impl NewWorldOpts {
    fn new() -> Self {
        Self {
            sel: 3, // Generate
            size_step: DEFAULT_SIZE_STEP,
            water_step: DEFAULT_WATER_STEP,
            seed: world::random_seed(),
        }
    }
}

const NEW_WORLD_ROWS: usize = 5; // size, water, seed, generate, back

enum Screen {
    Main {
        sel: usize,
    },
    NewWorld(NewWorldOpts),
    Load {
        sel: usize,
        saves: Vec<SaveEntry>,
    },
    Play(Session),
    /// The settings page; `back` is the screen to return to (and, over a world, the
    /// scene drawn behind it so changes can be seen live).
    Settings {
        sel: usize,
        back: Box<Screen>,
    },
}

const MAIN_ITEMS: [&str; 5] = [
    "New World",
    "Load World",
    "Settings",
    "Toggle Fullscreen",
    "Quit",
];
const PAUSE_ITEMS: [&str; 5] = ["Resume", "Save", "Settings", "Main Menu", "Quit"];
/// Settings rows: one per field, then reset and back.
const SETTINGS_ROWS: usize = FIELDS.len() + 2;

/// The round buttons in the bottom corners while a world is open.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum UiButton {
    Debug,
    Help,
}

/// Keyboard and mouse shortcuts listed by the help tooltip.
const SHORTCUTS: [(&str, &str); 9] = [
    ("WASD/ARROWS", "MOVE"),
    ("Q / E", "ROTATE"),
    ("R / F", "TILT"),
    ("+ / -", "ZOOM"),
    ("SCROLL", "ZOOM"),
    ("DRAG", "PAN"),
    ("F5", "SAVE"),
    ("F11", "FULLSCREEN"),
    ("ESC", "MENU"),
];

fn ui_scale(height: f32) -> usize {
    (height as usize / 400).max(1)
}

const HELP_TITLE: &str = "KEYBOARD SHORTCUTS";

/// Sizes and positions of the in-world UI, derived from the window and the settings.
#[derive(Clone, Copy)]
struct Layout {
    w: f32,
    h: f32,
    ui: usize,
    /// Text scale in the panels: `ui` times the text-size setting.
    text: f32,
    /// Corner button radius.
    radius: i32,
    margin: i32,
}

impl Layout {
    fn new(w: f32, h: f32, settings: &Settings) -> Self {
        let ui = ui_scale(h);
        Self {
            w,
            h,
            ui,
            text: ui as f32 * settings.frac(0),
            radius: (ui as f32 * 10.0 * settings.frac(1)).round().max(4.0) as i32,
            margin: ui as i32 * 5,
        }
    }

    /// `n` panel units in pixels (a unit is 1px at the smallest UI scale and text size).
    fn t(&self, n: i32) -> i32 {
        (n as f32 * self.text).round() as i32
    }

    fn center(&self, b: UiButton) -> (i32, i32) {
        let (r, m) = (self.radius, self.margin);
        let y = self.h as i32 - m - r;
        match b {
            UiButton::Help => (m + r, y),
            UiButton::Debug => (self.w as i32 - m - r, y),
        }
    }

    fn drawer_width(&self) -> i32 {
        self.t(190)
    }

    /// Width of the shortcut-key column and of the whole help tooltip, in pixels.
    fn help_columns(&self) -> (i32, i32) {
        let mut keys = 0;
        let mut what = 0;
        for (k, w) in SHORTCUTS {
            keys = keys.max(font::text_width(k, self.text) as i32);
            what = what.max(font::text_width(w, self.text) as i32);
        }
        let title = font::text_width(HELP_TITLE, self.text) as i32;
        (
            keys + self.t(12),
            (keys + self.t(12) + what).max(title) + self.t(16),
        )
    }

    /// The help tooltip's rectangle (x, y, w, h), sitting just above the help button.
    fn help_rect(&self) -> (i32, i32, i32, i32) {
        let (_, by) = self.center(UiButton::Help);
        let (_, pw) = self.help_columns();
        let ph = self.t(28 + SHORTCUTS.len() as i32 * 13 + 6);
        (self.margin, by - self.radius - self.t(8) - ph, pw, ph)
    }
}

const BACKGROUND: u32 = 0x0B0F1A;
const TEXT: u32 = 0xE8ECF4;
const DIM: u32 = 0x8892A6;
const ACCENT: u32 = 0xE0B040;

pub struct Game {
    screen: Screen,
    held: HashSet<Key>,
    status: Option<(String, f32)>,
    drag_from: Option<(f32, f32)>,
    mouse: (f32, f32),
    view_w: f32,
    view_h: f32,
    mouse_in: bool,
    fps: u32,
    fps_time: f32,
    fps_frames: u32,
    settings: Settings,
    /// Write settings changes to disk (off in tests).
    persist: bool,
}

impl Game {
    pub fn new() -> Self {
        Self {
            screen: Screen::Main { sel: 0 },
            held: HashSet::new(),
            status: None,
            drag_from: None,
            mouse: (0.0, 0.0),
            view_w: 1280.0,
            view_h: 720.0,
            mouse_in: false,
            fps: 0,
            fps_time: 0.0,
            fps_frames: 0,
            settings: Settings::default(),
            persist: false,
        }
    }

    /// Loads the settings document and keeps it up to date from now on.
    pub fn load_settings(&mut self) {
        self.settings = settings::load();
        self.persist = true;
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn settings_changed(&mut self) {
        if self.persist
            && let Err(e) = settings::store(&self.settings)
        {
            self.say(format!("COULD NOT SAVE SETTINGS: {e}"));
        }
    }

    /// The open world, also while the settings page is on top of it.
    fn session(&self) -> Option<&Session> {
        match &self.screen {
            Screen::Play(s) => Some(s),
            Screen::Settings { back, .. } => match &**back {
                Screen::Play(s) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// Skips the menu and opens a world with the given settings (`--new-world`).
    pub fn start_world(&mut self, seed: u64, size_step: usize, water_step: usize) {
        let world = World::generate(seed, size_step, water_step);
        self.screen = Screen::Play(Session::new(world));
    }

    /// Skips the menu and opens a fresh default world.
    #[cfg(test)]
    pub fn start_new_world(&mut self) {
        self.start_world(world::random_seed(), DEFAULT_SIZE_STEP, DEFAULT_WATER_STEP);
    }

    /// Typed text; only the seed field on the new-world screen listens (hex digits).
    pub fn text_input(&mut self, text: &str) {
        if let Screen::NewWorld(o) = &mut self.screen
            && o.sel == 2
        {
            for d in text.chars().filter_map(|c| c.to_digit(16)) {
                o.seed = (o.seed << 4) | d as u64;
            }
        }
    }

    fn say(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), 3.0));
    }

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
                match (key, o.sel) {
                    (Key::Escape, _) | (Key::Enter, 4) => next = Some(Screen::Main { sel: 0 }),
                    (Key::Left, 0) => o.size_step = o.size_step.saturating_sub(1),
                    (Key::Right, 0) => o.size_step = (o.size_step + 1).min(SIZES.len() - 1),
                    (Key::Left, 1) => o.water_step = o.water_step.saturating_sub(1),
                    (Key::Right, 1) => o.water_step = (o.water_step + 1).min(WATER_PCTS.len() - 1),
                    (Key::Enter, 2) => o.seed = world::random_seed(),
                    (Key::Backspace, 2) => o.seed >>= 4,
                    (Key::Enter, 3) => {
                        let world = World::generate(o.seed, o.size_step, o.water_step);
                        next = Some(Screen::Play(Session::new(world)));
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
                                    next =
                                        Some(Screen::Play(Session::with_camera(d.world, d.camera)));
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
                    Key::Escape => s.paused = Some(0),
                    Key::Q => s.camera.rotate(-1),
                    Key::E => s.camera.rotate(1),
                    Key::Plus => s.camera.zoom_by(1.25),
                    Key::Minus => s.camera.zoom_by(0.8),
                    Key::Save => message = Some(save_session(s)),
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

    /// Tells the game the drawable size in pixels.
    pub fn set_view(&mut self, width: f32, height: f32) {
        self.view_w = width;
        self.view_h = height;
    }

    /// The mouse left the window, so nothing is hovered.
    pub fn mouse_left(&mut self) {
        self.mouse_in = false;
    }

    /// The tile under the cursor, if a world is open and the cursor is over it.
    pub fn hover(&self) -> Option<(u32, u32)> {
        match &self.screen {
            Screen::Play(s) => s.hover,
            _ => None,
        }
    }

    /// The 3D scene to render beneath the UI, if a world is open.
    pub fn scene(&self) -> Option<(&World, &Camera)> {
        self.session().map(|s| (&s.world, &s.camera))
    }

    /// The round button under the point, if a world is open and not paused.
    fn button_at(&self, x: f32, y: f32) -> Option<UiButton> {
        let Screen::Play(s) = &self.screen else {
            return None;
        };
        if s.paused.is_some() {
            return None;
        }
        let l = Layout::new(self.view_w, self.view_h, &self.settings);
        [UiButton::Debug, UiButton::Help].into_iter().find(|&b| {
            let (cx, cy) = l.center(b);
            let (dx, dy) = (x - cx as f32, y - cy as f32);
            let r = l.radius as f32;
            dx * dx + dy * dy <= r * r
        })
    }

    /// Whether the point is over a button or an open panel (so not over the world).
    fn over_ui(&self, x: f32, y: f32) -> bool {
        let Screen::Play(s) = &self.screen else {
            return false;
        };
        let l = Layout::new(self.view_w, self.view_h, &self.settings);
        if self.button_at(x, y).is_some() {
            return true;
        }
        if s.debug_open && x >= self.view_w - l.drawer_width() as f32 {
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
            return;
        }
        let (x, y) = self.mouse;
        if let Some(b) = self.button_at(x, y) {
            if let Screen::Play(s) = &mut self.screen {
                let flag = match b {
                    UiButton::Debug => &mut s.debug_open,
                    UiButton::Help => &mut s.help_open,
                };
                *flag = !*flag;
            }
            return;
        }
        if self.over_ui(x, y) {
            return;
        }
        self.drag_from = Some((x, y));
    }

    pub fn scroll(&mut self, lines: f32) {
        if let Screen::Play(s) = &mut self.screen
            && s.paused.is_none()
        {
            s.camera.zoom_by(1.1f32.powf(lines));
        }
    }

    pub fn update(&mut self, dt: f32) {
        // Frames per second, averaged over half-second windows.
        self.fps_time += dt;
        self.fps_frames += 1;
        if self.fps_time >= 0.5 {
            self.fps = (self.fps_frames as f32 / self.fps_time).round() as u32;
            self.fps_time = 0.0;
            self.fps_frames = 0;
        }
        if let Some((_, t)) = &mut self.status {
            *t -= dt;
            if *t <= 0.0 {
                self.status = None;
            }
        }
        let (mouse, view_w, view_h) = (self.mouse, self.view_w, self.view_h);
        let mouse_in = self.mouse_in && !self.over_ui(mouse.0, mouse.1);
        if let Screen::Play(s) = &mut self.screen {
            s.camera.update(dt);
            if s.paused.is_none() {
                let h = |a: Key, b: Key| {
                    (self.held.contains(&a) || self.held.contains(&b)) as i32 as f32
                };
                let right = h(Key::D, Key::Right) - h(Key::A, Key::Left);
                let down = h(Key::S, Key::Down) - h(Key::W, Key::Up);
                let tilt = h(Key::PitchUp, Key::PitchUp) - h(Key::PitchDown, Key::PitchDown);
                s.camera.pitch_by(tilt * dt);
                // Pan speed scales with how far out the camera is.
                let speed = 0.4 * s.camera.distance() * dt;
                if right != 0.0 || down != 0.0 {
                    let len = (right * right + down * down).sqrt();
                    s.camera.pan_screen(right / len * speed, down / len * speed);
                    s.camera.clamp_to(s.world.size);
                }
            }
            // The look-at point rides the terrain (or the water surface) beneath it.
            let ground = s
                .world
                .height_at(s.camera.x, s.camera.y)
                .max(s.world.sea_level);
            s.camera.focus_y += (ground - s.camera.focus_y) * (dt * 6.0).min(1.0);

            // Cast a ray through the cursor to find the tile under it.
            s.hover = if mouse_in && s.paused.is_none() && view_w > 0.0 && view_h > 0.0 {
                let ndc = (2.0 * mouse.0 / view_w - 1.0, 1.0 - 2.0 * mouse.1 / view_h);
                let (origin, dir) = s.camera.ray(ndc.0, ndc.1, view_w / view_h);
                let reach = s.camera.distance() * 3.0 + s.world.size as f32 * 1.5;
                s.world
                    .raycast(origin, dir, reach)
                    .map(|p| s.world.tile_at(p[0], p[2]))
            } else {
                None
            };
        }
    }

    /// A hash of everything `draw` depends on, so callers can skip redrawing an
    /// unchanged UI. Must include every value that influences the picture.
    pub fn ui_state(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &self.screen {
            Screen::Main { sel } => (0u8, *sel).hash(&mut h),
            Screen::NewWorld(o) => (3u8, o.sel, o.size_step, o.water_step, o.seed).hash(&mut h),
            Screen::Load { sel, saves } => {
                (1u8, *sel).hash(&mut h);
                for e in saves.iter().take(12) {
                    e.id.hash(&mut h);
                }
            }
            Screen::Settings { sel, back } => {
                (4u8, *sel, matches!(**back, Screen::Play(_))).hash(&mut h)
            }
            Screen::Play(s) => (
                2u8,
                s.world.id,
                s.camera.rot_steps.rem_euclid(4),
                s.camera.pitch.to_degrees().round() as i32,
                (s.camera.zoom * 100.0).round() as i32,
                s.paused,
                s.hover,
                s.debug_open,
                s.help_open,
            )
                .hash(&mut h),
        }
        self.status.as_ref().map(|(m, _)| m).hash(&mut h);
        self.fps.hash(&mut h);
        self.settings.hash(&mut h);
        if let Screen::Play(s) = &self.screen {
            self.button_at(self.mouse.0, self.mouse.1).hash(&mut h);
            if s.debug_open {
                ((s.camera.x * 10.0) as i32, (s.camera.y * 10.0) as i32).hash(&mut h);
            }
        }
        h.finish()
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        let ui = (canvas.height / 400).max(1);
        let cx = canvas.width as i32 / 2;
        let line = (ui * 12) as i32;
        match &self.screen {
            Screen::Main { sel } => {
                canvas.clear(BACKGROUND);
                canvas.text_centered(
                    cx,
                    canvas.height as i32 / 5,
                    "TRANSPORTATION SIM",
                    ui * 4,
                    ACCENT,
                );
                menu(
                    canvas,
                    &MAIN_ITEMS,
                    *sel,
                    canvas.height as i32 / 2 - line * 2,
                    ui,
                );
                canvas.text_centered(
                    cx,
                    canvas.height as i32 - line * 2,
                    "UP/DOWN + ENTER",
                    ui,
                    DIM,
                );
            }
            Screen::NewWorld(o) => {
                canvas.clear(BACKGROUND);
                canvas.text_centered(cx, canvas.height as i32 / 6, "NEW WORLD", ui * 3, ACCENT);
                let (label, tiles) = SIZES[o.size_step];
                let bars =
                    "=".repeat(o.water_step + 1) + &"-".repeat(WATER_PCTS.len() - o.water_step - 1);
                let rows = [
                    format!("SIZE  {label}  ({tiles} X {tiles})"),
                    format!("WATER  {bars}  {}%", WATER_PCTS[o.water_step]),
                    format!("SEED  {:016X}", o.seed),
                    "GENERATE".to_string(),
                    "BACK".to_string(),
                ];
                let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
                menu(canvas, &refs, o.sel, canvas.height as i32 / 3, ui);
                let hint = match o.sel {
                    0 | 1 => "LEFT/RIGHT CHANGE   UP/DOWN MOVE   ESC BACK",
                    2 => "TYPE HEX DIGITS   BACKSPACE DELETE   ENTER RANDOM",
                    _ => "UP/DOWN MOVE   ENTER SELECT   ESC BACK",
                };
                canvas.text_centered(cx, canvas.height as i32 - line * 2, hint, ui, DIM);
            }
            Screen::Load { sel, saves } => {
                canvas.clear(BACKGROUND);
                canvas.text_centered(cx, canvas.height as i32 / 6, "LOAD WORLD", ui * 3, ACCENT);
                let y0 = canvas.height as i32 / 3;
                if saves.is_empty() {
                    canvas.text_centered(cx, y0, "NO SAVED WORLDS", ui * 2, DIM);
                } else {
                    let names: Vec<String> = saves
                        .iter()
                        .take(12)
                        .map(|s| format!("WORLD {}", s.id))
                        .collect();
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                    menu(canvas, &refs, *sel, y0, ui);
                }
                canvas.text_centered(
                    cx,
                    canvas.height as i32 - line * 2,
                    "ENTER LOAD   ESC BACK",
                    ui,
                    DIM,
                );
            }
            Screen::Play(s) => {
                canvas.clear(0); // transparent: the 3D scene shows through
                let l = Layout::new(canvas.width as f32, canvas.height as f32, &self.settings);
                self.draw_play_ui(canvas, s, &l, false);
                if let Some(sel) = s.paused {
                    let h = canvas.height as i32;
                    let (pw, ph) = (ui as i32 * 220, ui as i32 * 150);
                    let top = h / 2 - ph / 2;
                    canvas.fill_rect(cx - pw / 2, top, pw, ph, shade(BACKGROUND, 1.6));
                    canvas.text_centered(cx, top + line / 2, "PAUSED", ui * 2, ACCENT);
                    menu(canvas, &PAUSE_ITEMS, sel, top + ui as i32 * 34, ui);
                }
            }
            Screen::Settings { sel, back } => {
                let over_world = if let Screen::Play(s) = &**back {
                    // Draw the real UI with both panels open so changes show live.
                    canvas.clear(0);
                    let l = Layout::new(canvas.width as f32, canvas.height as f32, &self.settings);
                    self.draw_play_ui(canvas, s, &l, true);
                    true
                } else {
                    canvas.clear(BACKGROUND);
                    false
                };
                let rows: Vec<String> = FIELDS
                    .iter()
                    .enumerate()
                    .map(|(i, f)| format!("{}  {}%", f.label, self.settings.field(i)))
                    .chain(["RESET DEFAULTS".to_string(), "BACK".to_string()])
                    .collect();
                let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
                let y0 = canvas.height as i32 / 3;
                if over_world {
                    let (pw, ph) = (ui as i32 * 260, ui as i32 * 190);
                    let (px, py) = (cx - pw / 2, y0 - ui as i32 * 36);
                    canvas.fill_rect_alpha(px, py, pw, ph, BACKGROUND, 235);
                    canvas.fill_rect(px, py, pw, ui as i32 * 2, ACCENT);
                }
                canvas.text_centered(cx, y0 - ui as i32 * 30, "SETTINGS", ui * 3, ACCENT);
                menu(canvas, &refs, *sel, y0, ui);
                let hint = "LEFT/RIGHT CHANGE   UP/DOWN MOVE   ENTER SELECT   ESC BACK";
                canvas.text_centered(cx, canvas.height as i32 - line * 2, hint, ui, DIM);
            }
        }
        if self.session().is_none() {
            let fps = format!("{} FPS", self.fps);
            let fps_x =
                canvas.width as i32 - font::text_width(&fps, (ui * 2) as f32) as i32 - line / 2;
            canvas.text_shadowed(fps_x, line / 2, &fps, ui * 2, TEXT);
        }
        if let Some((msg, _)) = &self.status {
            canvas.text_centered(cx, canvas.height as i32 - line * 4, msg, ui * 2, ACCENT);
        }
    }
}

impl Game {
    /// The in-world UI: the two round buttons, the debug drawer and the help tooltip.
    /// With `preview` both panels are drawn open (the settings page uses this).
    fn draw_play_ui(&self, canvas: &mut Canvas, s: &Session, l: &Layout, preview: bool) {
        let u = l.ui as i32;
        let panel_alpha = (self.settings.frac(3) * 255.0) as u8;
        let (debug_open, help_open) = (s.debug_open || preview, s.help_open || preview);
        if debug_open {
            self.draw_drawer(canvas, s, l, panel_alpha);
        }
        if help_open {
            let (x, y, pw, ph) = l.help_rect();
            canvas.fill_rect_alpha(x, y, pw, ph, BACKGROUND, panel_alpha);
            canvas.fill_rect(x, y, pw, u * 2, ACCENT);
            canvas.text_f(x + l.t(8), y + l.t(9), HELP_TITLE, l.text, ACCENT);
            let mut ry = y + l.t(28);
            for (key, what) in SHORTCUTS.iter() {
                canvas.text_f(x + l.t(8), ry, key, l.text, ACCENT);
                canvas.text_f(x + l.t(8) + l.help_columns().0, ry, what, l.text, TEXT);
                ry += l.t(13);
            }
        }
        let hovered = if preview {
            None
        } else {
            self.button_at(self.mouse.0, self.mouse.1)
        };
        for b in [UiButton::Debug, UiButton::Help] {
            let (cx, cy) = l.center(b);
            let r = l.radius;
            let open = match b {
                UiButton::Debug => debug_open,
                UiButton::Help => help_open,
            };
            // Translucent so the world shows through; firmer under the mouse.
            let base = self.settings.frac(2);
            let (fill_a, ring_a) = if hovered == Some(b) {
                ((base + 0.4).min(1.0), (base + 0.55).min(1.0))
            } else {
                (base, (base + 0.15).min(1.0))
            };
            let byte = |f: f32| (f * 255.0) as u8;
            canvas.fill_circle(cx, cy, r, if open { ACCENT } else { DIM }, byte(ring_a));
            canvas.fill_circle(cx, cy, r - u, shade(BACKGROUND, 1.8), byte(fill_a));
            let ink = if open { ACCENT } else { TEXT };
            let icon = match b {
                UiButton::Help => Icon::Help,
                UiButton::Debug => Icon::Bug,
            };
            let size = (r as f32 * 1.4).round() as usize;
            canvas.icon(cx - size as i32 / 2, cy - size as i32 / 2, icon, size, ink);
        }
    }

    fn draw_drawer(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let dw = l.drawer_width();
        let ch = canvas.height as i32;
        let x = canvas.width as i32 - dw;
        canvas.fill_rect_alpha(x, 0, dw, ch, BACKGROUND, alpha);
        canvas.fill_rect(x, 0, l.ui as i32 * 2, ch, ACCENT);
        let pad = l.t(10);
        canvas.text_f(x + pad, l.t(9), "DEBUG", l.text, ACCENT);
        let tile = match s.hover {
            Some((tx, tz)) => {
                let t = s.world.height_at(tx as f32 + 0.5, tz as f32 + 0.5);
                let sea = s.world.sea_level;
                if t < sea {
                    (
                        format!("{tx}, {tz}"),
                        format!("WATER, DEPTH {:.1}", sea - t),
                    )
                } else {
                    (format!("{tx}, {tz}"), format!("LAND, ELEV {:.1}", t - sea))
                }
            }
            None => ("-".to_string(), "-".to_string()),
        };
        let rows = [
            ("FPS", self.fps.to_string()),
            ("WORLD", s.world.id_string()),
            ("SEED", format!("{:016X}", s.world.seed)),
            ("SIZE", s.world.size_label().to_string()),
            ("WATER", format!("{}%", s.world.water_pct())),
            (
                "ROTATION",
                format!("{}", s.camera.rot_steps.rem_euclid(4) * 90),
            ),
            (
                "PITCH",
                format!("{}", s.camera.pitch.to_degrees().round() as i32),
            ),
            ("ZOOM", format!("{:.2}", s.camera.zoom)),
            ("CAMERA", format!("{:.1}, {:.1}", s.camera.x, s.camera.y)),
            ("TILE", tile.0),
            ("TERRAIN", tile.1),
        ];
        let right = x + dw - pad;
        let mut y = l.t(28);
        for (label, value) in rows {
            canvas.text_f(x + pad, y, label, l.text, DIM);
            let vw = font::text_width(&value, l.text) as i32;
            canvas.text_f(right - vw, y, &value, l.text, TEXT);
            y += l.t(13);
        }
    }
}

fn menu(canvas: &mut Canvas, items: &[&str], sel: usize, y0: i32, ui: usize) {
    let cx = canvas.width as i32 / 2;
    let step = (ui * 20) as i32;
    for (i, item) in items.iter().enumerate() {
        let (label, color) = if i == sel {
            (format!("> {item} <"), ACCENT)
        } else {
            (item.to_string(), TEXT)
        };
        canvas.text_centered(cx, y0 + i as i32 * step, &label, ui * 2, color);
    }
}

fn nav(sel: &mut usize, len: usize, key: Key) {
    match key {
        Key::Up | Key::W => *sel = (*sel + len - 1) % len,
        Key::Down | Key::S => *sel = (*sel + 1) % len,
        _ => {}
    }
}

fn save_session(s: &Session) -> String {
    let data = SaveData {
        world: s.world.clone(),
        camera: s.camera.clone(),
    };
    match save::save(&data) {
        Ok(_) => format!("Saved world {}", s.world.id_string()),
        Err(e) => format!("Save failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(canvas: &Canvas) -> usize {
        canvas.pixels.iter().filter(|&&p| p != 0).count()
    }

    fn angle(g: &Game) -> f32 {
        g.scene().expect("a world is open").1.angle
    }

    #[test]
    fn fps_tracks_frame_rate() {
        let mut g = Game::new();
        for _ in 0..120 {
            g.update(1.0 / 60.0);
        }
        assert_eq!(g.fps, 60);
        for _ in 0..60 {
            g.update(1.0 / 30.0);
        }
        assert_eq!(g.fps, 30);
    }

    /// Presses a key and releases it.
    fn tap(g: &mut Game, key: Key) {
        g.key_down(key);
        g.key_up(key);
    }

    #[test]
    fn corner_buttons_toggle_drawer_and_help() {
        let mut g = Game::new();
        g.start_new_world();
        g.set_view(1280.0, 720.0);
        let l = Layout::new(1280.0, 720.0, &Settings::default());
        let click = |g: &mut Game, b: UiButton| {
            let (x, y) = l.center(b);
            g.mouse_move(x as f32, y as f32);
            g.mouse_button(true);
            g.mouse_button(false);
        };
        let open = |g: &Game| match &g.screen {
            Screen::Play(s) => (s.debug_open, s.help_open),
            _ => unreachable!(),
        };
        assert_eq!(open(&g), (false, false));
        click(&mut g, UiButton::Debug);
        assert_eq!(open(&g), (true, false));
        click(&mut g, UiButton::Help);
        assert_eq!(open(&g), (true, true));
        let mut canvas = Canvas::new(1280, 720);
        g.update(0.016);
        g.draw(&mut canvas);
        assert!(lit(&canvas) > 0);
        assert_eq!(g.hover(), None, "no tile hover over a button");
        click(&mut g, UiButton::Debug);
        click(&mut g, UiButton::Help);
        assert_eq!(open(&g), (false, false));
    }

    #[test]
    fn settings_page_edits_and_returns_to_the_pause_menu() {
        let mut g = Game::new();
        g.start_new_world();
        tap(&mut g, Key::Escape);
        tap(&mut g, Key::Down);
        tap(&mut g, Key::Down); // Settings
        tap(&mut g, Key::Enter);
        assert!(matches!(g.screen, Screen::Settings { .. }));
        assert!(g.scene().is_some(), "the world stays visible behind it");
        let before = g.settings.text_size;
        tap(&mut g, Key::Right); // first row: text size
        assert!(g.settings.text_size > before);
        let mut canvas = Canvas::new(1280, 720);
        g.draw(&mut canvas);
        assert!(lit(&canvas) > 0);
        tap(&mut g, Key::Up); // wraps to Back
        tap(&mut g, Key::Up); // Reset
        tap(&mut g, Key::Enter);
        assert_eq!(g.settings, Settings::default());
        tap(&mut g, Key::Escape);
        match &g.screen {
            Screen::Play(s) => assert_eq!(s.paused, Some(2), "back on the pause menu"),
            _ => panic!("expected the world"),
        }
    }

    #[test]
    fn settings_open_from_the_main_menu() {
        let mut g = Game::new();
        tap(&mut g, Key::Down);
        tap(&mut g, Key::Down);
        tap(&mut g, Key::Enter);
        assert!(matches!(g.screen, Screen::Settings { .. }));
        assert!(g.scene().is_none());
        tap(&mut g, Key::Escape);
        assert!(matches!(g.screen, Screen::Main { .. }));
    }

    #[test]
    fn new_world_screen_sets_options_and_seed() {
        let mut g = Game::new();
        tap(&mut g, Key::Enter); // New World -> options (cursor starts on Generate)
        assert!(g.scene().is_none(), "still choosing options");
        tap(&mut g, Key::Up); // seed row (the cursor starts on Generate)
        for _ in 0..3 {
            tap(&mut g, Key::Backspace);
        }
        g.text_input("ab1");
        g.text_input("xyz!"); // non-hex is ignored
        tap(&mut g, Key::Up);
        tap(&mut g, Key::Up); // size row
        tap(&mut g, Key::Left);
        tap(&mut g, Key::Left); // clamps at S
        tap(&mut g, Key::Down);
        tap(&mut g, Key::Right);
        tap(&mut g, Key::Right); // water: 30 -> 50 -> 70
        tap(&mut g, Key::Down);
        tap(&mut g, Key::Down); // generate
        tap(&mut g, Key::Enter);
        let (world, _) = g.scene().expect("generated");
        assert_eq!(world.size, 64);
        assert_eq!(world.water_pct(), 70);
        assert_eq!(
            world.seed & 0xFFF,
            0xAB1,
            "typed hex lands in the low digits"
        );
    }

    #[test]
    fn same_options_regenerate_the_same_terrain() {
        let a = World::generate(0xABC, 0, 2);
        let b = World::generate(0xABC, 0, 2);
        assert_ne!(a.id, b.id, "each world still gets its own id");
        assert_eq!(a.sea_level, b.sea_level);
        assert_eq!(a.height_at(31.5, 17.25), b.height_at(31.5, 17.25));
    }

    #[test]
    fn menu_to_world_and_save_load() {
        let dir = std::env::temp_dir().join(format!("sim-test-{}", std::process::id()));
        // SAFETY: only this test touches SIM_SAVE_DIR.
        unsafe { std::env::set_var("SIM_SAVE_DIR", &dir) };

        let mut canvas = Canvas::new(1280, 720);
        let mut g = Game::new();
        assert!(g.scene().is_none(), "no 3D scene on the main menu");
        g.draw(&mut canvas);
        assert!(lit(&canvas) > 0, "main menu draws");

        tap(&mut g, Key::Enter); // New World options
        g.draw(&mut canvas);
        assert!(lit(&canvas) > 0, "options screen draws");
        tap(&mut g, Key::Enter); // Generate
        g.update(0.016);
        g.draw(&mut canvas);
        assert!(g.scene().is_some(), "world open");
        let hud = lit(&canvas);
        assert!(
            hud > 0 && hud < canvas.pixels.len() / 4,
            "play overlay is mostly transparent"
        );

        let start = angle(&g);
        g.key_down(Key::E); // rotate
        for _ in 0..60 {
            g.update(0.016);
        }
        assert!(angle(&g) > start + 1.0, "camera yaw animates");

        g.key_down(Key::PitchUp);
        let pitch = g.scene().unwrap().1.pitch;
        g.update(0.1);
        assert!(
            g.scene().unwrap().1.pitch > pitch,
            "holding R tilts the camera up"
        );
        g.key_up(Key::PitchUp);

        g.key_down(Key::Save);
        assert_eq!(save::list().len(), 1);
        let saved_seed = g.scene().unwrap().0.seed;

        g.key_down(Key::Escape); // pause
        g.key_down(Key::Down);
        g.key_down(Key::Down);
        g.key_down(Key::Down); // Main Menu
        g.key_down(Key::Enter);
        assert!(g.scene().is_none());
        g.key_down(Key::Down); // Load World
        g.key_down(Key::Enter);
        g.key_down(Key::Enter); // load first save
        let (world, cam) = g.scene().expect("loaded world");
        assert_eq!(world.seed, saved_seed, "the seed survives a save and load");
        assert_eq!(cam.rot_steps, 1);
        assert!(cam.pitch > DEFAULT_PITCH_FOR_TEST);

        assert_eq!(g.key_down(Key::Escape), Command::None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn camera_stays_in_the_world_and_follows_terrain() {
        let mut g = Game::new();
        g.start_new_world();
        g.key_down(Key::A);
        for _ in 0..600 {
            g.update(0.05);
        }
        let (world, cam) = g.scene().unwrap();
        assert!(cam.x >= 0.0 && cam.x <= world.size as f32);
        let ground = world.height_at(cam.x, cam.y).max(world.sea_level);
        assert!(
            (cam.focus_y - ground).abs() < 0.5,
            "focus {} vs ground {ground}",
            cam.focus_y
        );
    }

    const DEFAULT_PITCH_FOR_TEST: f32 = crate::camera::DEFAULT_PITCH;
}
