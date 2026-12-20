//! The full-screen menus: main, new world, load and settings, plus the pause
//! menu drawn over a world. `Game::draw` picks the screen.

use super::*;

/// Choices on the new-world screen.
pub(super) struct NewWorldOpts {
    pub(super) sel: usize,
    pub(super) terrain: Terrain,
    pub(super) size_step: usize,
    pub(super) water_step: usize,
    pub(super) seed: u64,
    pub(super) rivals: usize,
    pub(super) difficulty: Difficulty,
}

impl NewWorldOpts {
    pub(super) fn new() -> Self {
        Self {
            sel: GENERATE_ROW,
            terrain: Terrain::Generated,
            size_step: DEFAULT_SIZE_STEP,
            water_step: DEFAULT_WATER_STEP,
            seed: world::random_seed(),
            rivals: DEFAULT_RIVALS,
            difficulty: Difficulty::Normal,
        }
    }
}

/// Rows: terrain, size, water, seed, difficulty, rivals, generate, back.
pub(super) const NEW_WORLD_ROWS: usize = 8;
pub(super) const SEED_ROW: usize = 3;
const DIFFICULTY_ROW: usize = 4;
const RIVALS_ROW: usize = 5;
const GENERATE_ROW: usize = 6;
const BACK_ROW: usize = 7;

pub(super) const MAIN_ITEMS: [&str; 5] = [
    "New World",
    "Load World",
    "Settings",
    "Toggle Fullscreen",
    "Quit",
];
pub(super) const PAUSE_ITEMS: [&str; 5] = ["Resume", "Save", "Settings", "Main Menu", "Quit"];
/// Settings rows: one per field, crash reports, delete crash data, reset, back.
pub(super) const SETTINGS_ROWS: usize = FIELDS.len() + 4;
const CONSENT_ROW: usize = FIELDS.len();
const DELETE_ROW: usize = FIELDS.len() + 1;
const RESET_ROW: usize = FIELDS.len() + 2;

impl Game {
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
                let label = SIZES[o.size_step].0;
                let km = crate::world::size_km(o.size_step);
                let tiles = crate::world::tiles_per_side(o.size_step, crate::world::Scale::NEW);
                let bars =
                    "=".repeat(o.water_step + 1) + &"-".repeat(WATER_PCTS.len() - o.water_step - 1);
                let generated = o.terrain == Terrain::Generated;
                let rows = [
                    format!("TERRAIN  {}", if generated { "GENERATED" } else { "FLAT" }),
                    format!("SIZE  {label}  {km} A SIDE  ({tiles} X {tiles} TILES)"),
                    if generated {
                        format!("WATER  {bars}  {}%", WATER_PCTS[o.water_step])
                    } else {
                        "WATER  NONE".to_string()
                    },
                    if generated {
                        format!("SEED  {:016X}", o.seed)
                    } else {
                        "SEED  -".to_string()
                    },
                    format!("DIFFICULTY  {}", o.difficulty.label()),
                    match o.rivals {
                        0 => "RIVALS  NONE".to_string(),
                        n => format!("RIVALS  {n}"),
                    },
                    "GENERATE".to_string(),
                    "BACK".to_string(),
                ];
                let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
                menu(canvas, &refs, o.sel, canvas.height as i32 / 3, ui);
                let hint = match o.sel {
                    0..=2 | 4 | 5 => "LEFT/RIGHT CHANGE   UP/DOWN MOVE   ESC BACK",
                    SEED_ROW if generated => "TYPE HEX DIGITS   BACKSPACE DELETE   ENTER RANDOM",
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
            Screen::CrashReport(c) => self.draw_crash_report(canvas, c),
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
                    .chain([
                        format!("CRASH REPORTS  {}", consent_label(self.consent)),
                        if self.confirm_delete {
                            "DELETE CRASH DATA?  ENTER AGAIN".to_string()
                        } else {
                            "DELETE CRASH DATA".to_string()
                        },
                        "RESET DEFAULTS".to_string(),
                        "BACK".to_string(),
                    ])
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

/// What a key press leads to, carried out by `Game::key_down` once the screen
/// is no longer borrowed.
pub(super) struct KeyOutcome {
    pub(super) cmd: Command,
    pub(super) next: Option<Screen>,
    pub(super) message: Option<String>,
    pub(super) open_settings: bool,
    pub(super) close_settings: bool,
    pub(super) settings_dirty: bool,
    /// A new crash report choice, and a step of the CRASH REPORTS row.
    pub(super) consent: Option<debug::Consent>,
    pub(super) consent_step: i32,
    pub(super) delete_crash: bool,
}

impl KeyOutcome {
    pub(super) fn new() -> Self {
        Self {
            cmd: Command::None,
            next: None,
            message: None,
            open_settings: false,
            close_settings: false,
            settings_dirty: false,
            consent: None,
            consent_step: 0,
            delete_crash: false,
        }
    }
}

pub(super) fn main_key(sel: &mut usize, key: Key, out: &mut KeyOutcome) {
    nav(sel, MAIN_ITEMS.len(), key);
    if key == Key::Enter {
        match *sel {
            0 => out.next = Some(Screen::NewWorld(NewWorldOpts::new())),
            1 => {
                out.next = Some(Screen::Load {
                    sel: 0,
                    saves: save::list(),
                })
            }
            2 => out.open_settings = true,
            3 => out.cmd = Command::ToggleFullscreen,
            _ => out.cmd = Command::Quit,
        }
    }
}

pub(super) fn settings_key(
    sel: &mut usize,
    key: Key,
    settings: &mut Settings,
    out: &mut KeyOutcome,
) {
    nav(sel, SETTINGS_ROWS, key);
    let dir = match key {
        Key::Left | Key::A => -1,
        Key::Right | Key::D => 1,
        _ => 0,
    };
    if *sel < FIELDS.len() && dir != 0 {
        settings.nudge(*sel, dir);
        out.settings_dirty = true;
    }
    if *sel == CONSENT_ROW && (dir != 0 || key == Key::Enter) {
        out.consent_step = if dir == 0 { 1 } else { dir };
    }
    match key {
        Key::Escape => out.close_settings = true,
        Key::Enter if *sel == DELETE_ROW => out.delete_crash = true,
        Key::Enter if *sel == RESET_ROW => {
            *settings = Settings::default();
            out.settings_dirty = true;
        }
        Key::Enter if *sel > RESET_ROW => out.close_settings = true,
        _ => {}
    }
}

pub(super) fn new_world_key(o: &mut NewWorldOpts, key: Key, out: &mut KeyOutcome) {
    nav(&mut o.sel, NEW_WORLD_ROWS, key);
    let generated = o.terrain == Terrain::Generated;
    match (key, o.sel) {
        (Key::Escape, _) | (Key::Enter, BACK_ROW) => out.next = Some(Screen::Main { sel: 0 }),
        (Key::Left | Key::Right | Key::Enter, 0) => {
            o.terrain = match o.terrain {
                Terrain::Generated => Terrain::Flat,
                Terrain::Flat => Terrain::Generated,
            }
        }
        (Key::Left, 1) => o.size_step = o.size_step.saturating_sub(1),
        (Key::Right, 1) => o.size_step = (o.size_step + 1).min(SIZES.len() - 1),
        (Key::Left, 2) if generated => o.water_step = o.water_step.saturating_sub(1),
        (Key::Right, 2) if generated => o.water_step = (o.water_step + 1).min(WATER_PCTS.len() - 1),
        (Key::Enter, SEED_ROW) if generated => o.seed = world::random_seed(),
        (Key::Backspace, SEED_ROW) if generated => o.seed >>= 4,
        (Key::Left | Key::Right, DIFFICULTY_ROW) => {
            o.difficulty = o.difficulty.step(if key == Key::Left { -1 } else { 1 });
            o.rivals = o.difficulty.rules().rivals.min(MAX_RIVALS);
        }
        (Key::Left, RIVALS_ROW) => o.rivals = o.rivals.saturating_sub(1),
        (Key::Right, RIVALS_ROW) => o.rivals = (o.rivals + 1).min(MAX_RIVALS),
        (Key::Enter, GENERATE_ROW) => {
            let world = match o.terrain {
                Terrain::Generated => World::generate(o.seed, o.size_step, o.water_step),
                Terrain::Flat => World::flat_new(o.seed, o.size_step),
            };
            out.next = Some(Screen::Play(Session::new(world, o.rivals, o.difficulty)));
        }
        _ => {}
    }
}

pub(super) fn load_key(sel: &mut usize, saves: &[SaveEntry], key: Key, out: &mut KeyOutcome) {
    nav(sel, saves.len().max(1), key);
    match key {
        Key::Escape => out.next = Some(Screen::Main { sel: 1 }),
        Key::Enter => {
            if let Some(entry) = saves.get(*sel) {
                match save::load(&entry.path) {
                    Ok(d) => {
                        out.message = Some(format!("Loaded world {}", d.world.id_string()));
                        let camera = super::saved_camera::from_save(d.camera, &d.world);
                        out.next = Some(Screen::Play(Session::with_camera(d.world, camera, d.sim)));
                    }
                    Err(e) => out.message = Some(format!("Load failed: {e}")),
                }
            }
        }
        _ => {}
    }
}
