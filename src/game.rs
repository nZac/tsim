//! Game state and logic, independent of the windowing layer so it can be tested headless.

use crate::camera::Camera;
use crate::font;
use crate::gfx::{Canvas, shade};
use crate::save::{self, SaveData, SaveEntry};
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
    Main { sel: usize },
    NewWorld(NewWorldOpts),
    Load { sel: usize, saves: Vec<SaveEntry> },
    Play(Session),
}

const MAIN_ITEMS: [&str; 4] = ["New World", "Load World", "Toggle Fullscreen", "Quit"];
const PAUSE_ITEMS: [&str; 4] = ["Resume", "Save", "Main Menu", "Quit"];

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
                        2 => cmd = Command::ToggleFullscreen,
                        _ => cmd = Command::Quit,
                    }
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
                            2 => next = Some(Screen::Main { sel: 0 }),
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
        match &self.screen {
            Screen::Play(s) => Some((&s.world, &s.camera)),
            _ => None,
        }
    }

    pub fn mouse_button(&mut self, pressed: bool) {
        self.drag_from = pressed.then_some(self.mouse);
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
        let (mouse, mouse_in, view_w, view_h) =
            (self.mouse, self.mouse_in, self.view_w, self.view_h);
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
            Screen::Play(s) => (
                2u8,
                s.world.id,
                s.camera.rot_steps.rem_euclid(4),
                s.camera.pitch.to_degrees().round() as i32,
                (s.camera.zoom * 100.0).round() as i32,
                s.paused,
                s.hover,
            )
                .hash(&mut h),
        }
        self.status.as_ref().map(|(m, _)| m).hash(&mut h);
        self.fps.hash(&mut h);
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
                let deg = (s.camera.rot_steps.rem_euclid(4)) * 90;
                let hud = format!(
                    "WORLD {}   ROT {}   PITCH {}   ZOOM {:.2}",
                    s.world.id_string(),
                    deg,
                    s.camera.pitch.to_degrees().round() as i32,
                    s.camera.zoom
                );
                canvas.text_shadowed(line / 2, line / 2, &hud, ui * 2, TEXT);
                let info = format!(
                    "SEED {:016X}   SIZE {}   WATER {}%",
                    s.world.seed,
                    s.world.size_label(),
                    s.world.water_pct()
                );
                canvas.text_shadowed(line / 2, line / 2 + ui as i32 * 18, &info, ui * 2, TEXT);
                let tile = match s.hover {
                    Some((x, z)) => {
                        let h = s.world.height_at(x as f32 + 0.5, z as f32 + 0.5);
                        if h < s.world.sea_level {
                            format!("TILE {x}, {z}   WATER   DEPTH {:.1}", s.world.sea_level - h)
                        } else {
                            format!("TILE {x}, {z}   LAND   ELEV {:.1}", h - s.world.sea_level)
                        }
                    }
                    None => "TILE -".to_string(),
                };
                canvas.text_shadowed(line / 2, line / 2 + ui as i32 * 36, &tile, ui * 2, ACCENT);
                let hint = "WASD MOVE   Q/E ROTATE   R/F TILT   +/- ZOOM   F5 SAVE   F11 FULLSCREEN   ESC MENU";
                canvas.text_shadowed(line / 2, canvas.height as i32 - line * 2, hint, ui, TEXT);
                if let Some(sel) = s.paused {
                    let h = canvas.height as i32;
                    let (pw, ph) = (ui as i32 * 220, ui as i32 * 130);
                    canvas.fill_rect(cx - pw / 2, h / 2 - ph / 2, pw, ph, shade(BACKGROUND, 1.6));
                    canvas.text_centered(cx, h / 2 - ph / 2 + line / 2, "PAUSED", ui * 2, ACCENT);
                    menu(canvas, &PAUSE_ITEMS, sel, h / 2 - line, ui);
                }
            }
        }
        let fps = format!("{} FPS", self.fps);
        let fps_x = canvas.width as i32 - font::text_width(&fps, ui * 2) as i32 - line / 2;
        canvas.text_shadowed(fps_x, line / 2, &fps, ui * 2, TEXT);
        if let Some((msg, _)) = &self.status {
            canvas.text_centered(cx, canvas.height as i32 - line * 4, msg, ui * 2, ACCENT);
        }
    }
}

fn menu(canvas: &mut Canvas, items: &[&str], sel: usize, y0: i32, ui: usize) {
    let cx = canvas.width as i32 / 2;
    let step = (ui * 16) as i32;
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
