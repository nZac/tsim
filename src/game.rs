//! Game state and logic, independent of the windowing layer so it can be tested headless.

use crate::camera::Camera;
use crate::font;
use crate::gfx::{Canvas, shade};
use crate::save::{self, SaveData, SaveEntry};
use crate::world::World;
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
}

enum Screen {
    Main { sel: usize },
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
    view_h: f32,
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
            view_h: 720.0,
            fps: 0,
            fps_time: 0.0,
            fps_frames: 0,
        }
    }

    /// Skips the menu and opens a fresh world (`--new-world`).
    pub fn start_new_world(&mut self) {
        let world = World::new();
        let camera = Camera::centered(world.size);
        self.screen = Screen::Play(Session {
            world,
            camera,
            paused: None,
        });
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
                        0 => {
                            let world = World::new();
                            let camera = Camera::centered(world.size);
                            next = Some(Screen::Play(Session {
                                world,
                                camera,
                                paused: None,
                            }));
                        }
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
            Screen::Load { sel, saves } => {
                nav(sel, saves.len().max(1), key);
                match key {
                    Key::Escape => next = Some(Screen::Main { sel: 1 }),
                    Key::Enter => {
                        if let Some(entry) = saves.get(*sel) {
                            match save::load(&entry.path) {
                                Ok(d) => {
                                    message = Some(format!("Loaded world {}", d.world.id_string()));
                                    next = Some(Screen::Play(Session {
                                        world: d.world,
                                        camera: d.camera,
                                        paused: None,
                                    }));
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
        if let (Some(from), Screen::Play(s)) = (self.drag_from, &mut self.screen) {
            if s.paused.is_none() {
                let (dx, dy) = (x - from.0, y - from.1);
                // Grab-the-ground panning: the world follows the cursor.
                let tpp = s.camera.tiles_per_pixel(self.view_h);
                let down = -dy * tpp / s.camera.pitch.sin();
                s.camera.pan_screen(-dx * tpp, down);
            }
            self.drag_from = Some((x, y));
        }
    }

    /// Tells the game the drawable size in pixels.
    pub fn set_view(&mut self, height: f32) {
        self.view_h = height;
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
                let speed = 10.0 * dt / s.camera.zoom.max(0.5);
                if right != 0.0 || down != 0.0 {
                    let len = (right * right + down * down).sqrt();
                    s.camera.pan_screen(right / len * speed, down / len * speed);
                }
            }
        }
    }

    /// A hash of everything `draw` depends on, so callers can skip redrawing an
    /// unchanged UI. Must include every value that influences the picture.
    pub fn ui_state(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &self.screen {
            Screen::Main { sel } => (0u8, *sel).hash(&mut h),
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
                canvas.text(line / 2, line / 2, &hud, ui * 2, TEXT);
                let hint = "WASD MOVE   Q/E ROTATE   R/F TILT   +/- ZOOM   F5 SAVE   F11 FULLSCREEN   ESC MENU";
                canvas.text(line / 2, canvas.height as i32 - line * 2, hint, ui, DIM);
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
        canvas.text(fps_x, line / 2, &fps, ui * 2, DIM);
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

        g.key_down(Key::Enter); // New World
        g.key_up(Key::Enter);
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

        g.key_down(Key::Escape); // pause
        g.key_down(Key::Down);
        g.key_down(Key::Down); // Main Menu
        g.key_down(Key::Enter);
        assert!(g.scene().is_none());
        g.key_down(Key::Down); // Load World
        g.key_down(Key::Enter);
        g.key_down(Key::Enter); // load first save
        let (world, cam) = g.scene().expect("loaded world");
        assert_eq!(cam.rot_steps, 1);
        assert!(cam.pitch > DEFAULT_PITCH_FOR_TEST);
        let _ = world;

        assert_eq!(g.key_down(Key::Escape), Command::None);
        let _ = std::fs::remove_dir_all(dir);
    }

    const DEFAULT_PITCH_FOR_TEST: f32 = crate::camera::DEFAULT_PITCH;
}
