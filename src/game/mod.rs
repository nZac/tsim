//! Game state and logic, independent of the windowing layer so it can be tested headless.

use crate::debug;
use crate::render::camera::Camera;
use crate::save::{self, SaveData, SaveEntry};
use crate::settings::{self, FIELDS, Settings};
use crate::sim::clock::Clock;
use crate::sim::company::PLAYER;
use crate::sim::economy::{fmt_money, fmt_money_short};
use crate::sim::{Difficulty, Sim};
use crate::ui::font;
use crate::ui::gfx::{Canvas, shade};
use crate::ui::icons::Icon;
use crate::world::{
    self, DEFAULT_SIZE_STEP, DEFAULT_WATER_STEP, SIZES, Terrain, WATER_PCTS, World,
};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

mod crash;
mod hud;
mod input;
mod inspect;
mod labels;
mod layout;
mod menus;
mod news;
mod panels;
mod saved_camera;
#[cfg(test)]
mod tests;
mod tools;
mod windows;

use crash::*;
use input::{inside, nav};
use inspect::*;
use labels::*;
use layout::*;
use menus::*;
use panels::*;
use tools::*;
use windows::*;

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
    /// Pause or resume time.
    Space,
    /// Slower.
    Comma,
    /// Faster.
    Period,
    /// Company finances.
    C,
    /// Number keys pick toolbar buttons (1 is the first).
    Tool(usize),
    /// Another bus on the selected bus's route.
    N,
    /// Sell / remove the selected thing.
    Delete,
    /// The news panel.
    L,
    /// The timetable window.
    T,
    /// The assets window.
    V,
    /// The industries window.
    I,
}

impl Key {
    /// A key by a short name, for the `--press` dev flag.
    pub fn from_name(name: &str) -> Option<Key> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "c" => Key::C,
            "space" => Key::Space,
            "period" | "." => Key::Period,
            "comma" | "," => Key::Comma,
            "esc" | "escape" => Key::Escape,
            "enter" => Key::Enter,
            "q" => Key::Q,
            "e" => Key::E,
            "plus" | "+" => Key::Plus,
            "minus" | "-" => Key::Minus,
            "n" => Key::N,
            "delete" => Key::Delete,
            "l" => Key::L,
            "t" => Key::T,
            "v" => Key::V,
            "i" => Key::I,
            n if n.len() == 1 && n.as_bytes()[0].is_ascii_digit() => {
                Key::Tool((n.as_bytes()[0] - b'0') as usize)
            }
            _ => return None,
        })
    }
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
    sim: Sim,
    clock: Clock,
    /// `Some(selection)` while the pause menu is open.
    paused: Option<usize>,
    /// The tile under the mouse cursor, if any.
    hover: Option<(u32, u32)>,
    /// Which panels are open.
    panels: Panels,
    tools: ToolState,
    popups: Vec<Popup>,
    /// What the inspector panel shows.
    selected: Option<Selection>,
    /// The point on the ground under the mouse (x, z), if any.
    hover_point: Option<[f32; 2]>,
    /// The camera follows this vehicle.
    follow: Option<crate::sim::vehicles::VehicleId>,
    preview_cache: std::cell::RefCell<Option<(u64, Option<Preview>)>>,
    /// The newest news item already shown, and the one on the ticker (with
    /// seconds left).
    news_seen: u32,
    ticker: Option<(u32, f32)>,
    /// The window open over the middle of the screen, if any.
    window: Option<Window>,
}

/// Something picked with the Inspect tool.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Selection {
    Town(crate::sim::towns::TownId),
    Station(crate::sim::stations::StationId),
    Vehicle(crate::sim::vehicles::VehicleId),
    Industry(crate::sim::industry::IndustryId),
}

impl Session {
    /// Opens a world with the camera centred on it.
    fn new(world: World, rivals: usize, difficulty: Difficulty) -> Self {
        let mut camera = Camera::centered(world.size, world.scale());
        let sim = Sim::new_with(&world, rivals, difficulty);
        // Start over the town nearest the middle, close enough to see its streets.
        let mid = (world.size / 2, world.size / 2);
        match sim.nearest_town(mid) {
            Some((id, _)) => {
                let c = sim.towns[id as usize].center;
                (camera.x, camera.y) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
                camera.zoom = crate::render::camera::DEFAULT_ZOOM;
            }
            None => {
                camera.zoom = 0.2; // far enough out to see the shape of the land
                (camera.x, camera.y) = world.land_near_centre();
            }
        }
        Self::with_camera(world, camera, sim)
    }

    fn with_camera(world: World, mut camera: Camera, sim: Sim) -> Self {
        camera.focus_y = world.height_at(camera.x, camera.y).max(world.sea_level);
        Self {
            world,
            camera,
            sim,
            clock: Clock::default(),
            paused: None,
            hover: None,
            panels: Panels::default(),
            tools: ToolState::new(),
            popups: Vec::new(),
            selected: None,
            hover_point: None,
            follow: None,
            preview_cache: std::cell::RefCell::new(None),
            news_seen: 0,
            ticker: None,
            window: None,
        }
    }
}

/// Built-in rival companies in a new world, by default and at most.
pub const DEFAULT_RIVALS: usize = 2;
pub const MAX_RIVALS: usize = 3;

// Only one Screen exists at a time, so the size of `Play` doesn't matter.
#[allow(clippy::large_enum_variant)]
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
    /// Shown on launch when the last run left a crash report.
    CrashReport(CrashScreen),
    /// The settings page; `back` is the screen to return to (and, over a world, the
    /// scene drawn behind it so changes can be seen live).
    Settings {
        sel: usize,
        back: Box<Screen>,
    },
}

/// The round buttons in the bottom corners while a world is open.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum UiButton {
    Debug,
    Help,
    /// A speed step in the top bar (0 is pause).
    Speed(usize),
    /// The company's money in the top bar; opens the finances.
    Money,
    /// A button on the toolbar.
    Group(Group),
    /// A tool in the menu open above the toolbar.
    Tool(Tool),
    /// A button in the inspector.
    Action(Action),
    /// A toolbar button that opens a window.
    Window(WindowKind),
    /// Something clickable in the open window.
    Click(Click),
}

pub struct Game {
    screen: Screen,
    held: HashSet<Key>,
    status: Option<(String, f32)>,
    /// An outside agent playing a rival over TCP, if one was asked for.
    agent: Option<AgentLink>,
    drag_from: Option<(f32, f32)>,
    /// Where the right button went down, and whether it has since moved (a drag
    /// pans; a click without moving cancels).
    right_down: Option<((f32, f32), bool)>,
    /// Same for the left button with the Inspect tool (a click selects).
    left_down: Option<((f32, f32), bool)>,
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
    /// The CRASH REPORTS choice, as stored in `crashes/consent`.
    consent: debug::Consent,
    /// DELETE CRASH DATA was pressed once and waits for a second press.
    confirm_delete: bool,
    /// Whether this build can send reports, and how (replaced in tests).
    can_send: bool,
    send: SendFn,
    /// A send started at launch because consent is ALWAYS.
    auto_send: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Seconds since the entity counts were last published.
    counts_time: f32,
}

impl Game {
    pub fn new() -> Self {
        let launch = crash::launch();
        Self {
            screen: launch.screen,
            consent: launch.consent,
            auto_send: launch.auto,
            confirm_delete: false,
            can_send: !cfg!(test) && debug::can_send(),
            send: debug::send,
            counts_time: 0.0,
            held: HashSet::new(),
            status: None,
            agent: None,
            drag_from: None,
            right_down: None,
            left_down: None,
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
    pub fn start_world(
        &mut self,
        terrain: Terrain,
        seed: u64,
        size_step: usize,
        water_step: usize,
        rivals: usize,
        difficulty: Difficulty,
    ) {
        let world = match terrain {
            Terrain::Generated => World::generate(seed, size_step, water_step),
            Terrain::Flat => World::flat_new(seed, size_step),
        };
        self.screen = Screen::Play(Session::new(world, rivals, difficulty));
    }

    /// Dev: carries out a sim command for the player in the open world.
    pub fn dev_command(&mut self, json: &str) -> Result<(), String> {
        let Screen::Play(s) = &mut self.screen else {
            return Err("no world open".into());
        };
        let cmd: crate::sim::command::Command =
            serde_json::from_str(json).map_err(|e| e.to_string())?;
        s.sim
            .apply(&s.world, PLAYER, &cmd)
            .map(|_| ())
            .map_err(|r| r.to_string())
    }

    /// Dev: plans and builds a road between two tiles for the player.
    pub fn dev_connect(&mut self, a: (u32, u32), b: (u32, u32)) -> Result<(), String> {
        let Screen::Play(s) = &mut self.screen else {
            return Err("no world open".into());
        };
        let path = s.sim.plan_road(&s.world, a, b).ok_or("no way through")?;
        let cmd = crate::sim::command::Command::BuildRoad { path };
        s.sim
            .apply(&s.world, PLAYER, &cmd)
            .map(|_| ())
            .map_err(|r| r.to_string())
    }

    /// Dev: runs the open world's clock `days` days forward (for screenshots
    /// of grown towns).
    pub fn dev_days(&mut self, days: &str) -> Result<(), String> {
        let Screen::Play(s) = &mut self.screen else {
            return Err("no world open".into());
        };
        let days: u64 = days.parse().map_err(|_| "expected a number of days")?;
        for _ in 0..days * crate::sim::TICKS_PER_DAY {
            s.sim.step(&s.world);
        }
        Ok(())
    }

    /// Dev: selects a town, so the inspector shows it.
    pub fn dev_select_town(&mut self, id: &str) -> Result<(), String> {
        let Screen::Play(s) = &mut self.screen else {
            return Err("no world open".into());
        };
        let id = id.parse().map_err(|_| "expected a town id")?;
        s.selected = Some(Selection::Town(id));
        Ok(())
    }

    /// Dev: prints the open world's towns.
    pub fn dev_list_towns(&self) {
        if let Some(s) = self.session() {
            for t in &s.sim.towns {
                println!(
                    "{} {} at {},{} pop {}",
                    t.id, t.name, t.center.0, t.center.1, t.population
                );
            }
        }
    }

    /// Lets an agent connect on 127.0.0.1:`port` and play company `company`.
    pub fn listen_for_agent(&mut self, port: u16, company: u8) -> std::io::Result<()> {
        let rx = crate::agent_server::listen(port)?;
        self.agent = Some(AgentLink {
            rx,
            company,
            waiting: Vec::new(),
        });
        Ok(())
    }

    /// Dev: selects a bus and has the camera follow it.
    pub fn dev_follow(&mut self, id: u32) {
        if let Screen::Play(s) = &mut self.screen {
            s.selected = Some(Selection::Vehicle(id));
            s.follow = Some(id);
        }
    }

    /// Dev: points the camera at a tile with a zoom.
    pub fn dev_look(&mut self, x: f32, z: f32, zoom: f32) {
        if let Screen::Play(s) = &mut self.screen {
            (s.camera.x, s.camera.y, s.camera.zoom) = (x, z, zoom);
            s.camera.focus_y = s.world.surface_at(x, z);
        }
    }

    /// Skips the menu and opens a fresh default world.
    #[cfg(test)]
    pub fn start_new_world(&mut self) {
        self.start_world(
            Terrain::Generated,
            world::random_seed(),
            DEFAULT_SIZE_STEP,
            DEFAULT_WATER_STEP,
            0,
            Difficulty::Normal,
        );
    }

    /// Typed text; only the seed field on the new-world screen listens (hex digits).
    pub fn text_input(&mut self, text: &str) {
        if let Screen::NewWorld(o) = &mut self.screen
            && o.sel == SEED_ROW
            && o.terrain == Terrain::Generated
        {
            for d in text.chars().filter_map(|c| c.to_digit(16)) {
                o.seed = (o.seed << 4) | d as u64;
            }
        }
    }

    fn say(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), 3.0));
    }

    /// Tells the game the drawable size in pixels.
    pub fn set_view(&mut self, width: f32, height: f32) {
        self.view_w = width;
        self.view_h = height;
    }

    /// The mouse left the window, so nothing is hovered.
    /// The tile under the cursor, if a world is open and the cursor is over it.
    pub fn hover(&self) -> Option<(u32, u32)> {
        match &self.screen {
            Screen::Play(s) => s.hover,
            _ => None,
        }
    }

    /// The 3D scene to render beneath the UI, if a world is open.
    #[cfg(test)]
    pub fn scene(&self) -> Option<(&World, &Camera)> {
        self.session().map(|s| (&s.world, &s.camera))
    }

    /// What to draw in 3D this frame, if a world is open.
    pub fn frame(&self) -> Option<crate::render::Frame<'_>> {
        let s = self.session()?;
        let overlay = match &self.screen {
            Screen::Play(s) if s.paused.is_none() => {
                s.preview().map(|p| p.tiles).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        Some(crate::render::Frame {
            world: &s.world,
            camera: &s.camera,
            sim: &s.sim,
            hover: self.hover(),
            outline_width: self.settings.outline_width(),
            shadows: self.settings.shadows(),
            overlay,
            ghost: s.ghost(),
            alpha: s.clock.alpha(),
            selected_vehicle: match s.selected {
                Some(Selection::Vehicle(id)) => Some(id),
                _ => None,
            },
        })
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
        if let Screen::CrashReport(c) = &mut self.screen {
            c.poll();
        }
        if let Some(rx) = &self.auto_send
            && let Ok(r) = rx.try_recv()
        {
            self.auto_send = None;
            self.say(match r {
                Ok(id) => format!("CRASH REPORT SENT: {id}"),
                Err(_) => "COULD NOT SEND, SAVED ON THIS COMPUTER".to_string(),
            });
        }
        // The memory watchdog reads these counts; it never touches the sim.
        self.counts_time += dt;
        if self.counts_time >= 1.0 {
            self.counts_time = 0.0;
            if let Some(s) = self.session() {
                debug::publish_counts(s.sim.counts());
            }
        }
        let (mouse, view_w, view_h) = (self.mouse, self.view_w, self.view_h);
        let mouse_in = self.mouse_in && !self.over_ui(mouse.0, mouse.1);
        if let Screen::Play(s) = &mut self.screen {
            s.camera.update(dt);
            for p in &mut s.popups {
                p.age += dt;
            }
            s.popups.retain(|p| p.age < POPUP_SECONDS);
            if s.paused.is_none() {
                for _ in 0..s.clock.advance(dt) {
                    s.sim.step(&s.world);
                }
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
            let hit = if mouse_in && s.paused.is_none() && view_w > 0.0 && view_h > 0.0 {
                let ndc = (2.0 * mouse.0 / view_w - 1.0, 1.0 - 2.0 * mouse.1 / view_h);
                let (origin, dir) = s.camera.ray(ndc.0, ndc.1, view_w / view_h);
                let reach = s.camera.distance() * 3.0 + s.world.size as f32 * 1.5;
                s.world.raycast(origin, dir, reach)
            } else {
                None
            };
            s.hover = hit.map(|p| s.world.tile_at(p[0], p[2]));
            s.hover_point = hit.map(|p| [p[0], p[2]]);

            // The camera rides along with a followed bus.
            if let Some(id) = s.follow {
                match s.sim.vehicle(id) {
                    Some(v) => {
                        let (p, _) = crate::sim::Sim::vehicle_pose(v, s.clock.alpha());
                        (s.camera.x, s.camera.y) = (p[0], p[1]);
                    }
                    None => s.follow = None,
                }
            }
            s.update_news(dt);
            if let Some(link) = &mut self.agent {
                link.serve(s);
            }
            // Money earned floats up from the stop.
            for e in s.sim.events.drain(..) {
                match e {
                    crate::sim::Event::Income {
                        company,
                        tile,
                        amount,
                    } if company == PLAYER => s.popups.push(Popup::money(tile, amount)),
                    _ => {}
                }
            }
        }
    }
}

impl Session {
    /// The world as save-file text, for crash reports.
    pub(super) fn snapshot_text(&self) -> String {
        save::encode(&self.session_data())
    }

    fn session_data(&self) -> SaveData {
        SaveData {
            world: self.world.clone(),
            camera: saved_camera::to_save(&self.camera),
            sim: self.sim.clone(),
        }
    }
}

fn save_session(s: &Session) -> String {
    let data = s.session_data();
    match save::save(&data) {
        Ok(_) => format!("Saved world {}", s.world.id_string()),
        Err(e) => format!("Save failed: {e}"),
    }
}

/// Requests from an outside agent, handled between frames.
struct AgentLink {
    rx: std::sync::mpsc::Receiver<crate::agent_server::Incoming>,
    company: u8,
    /// Waits not yet over: the tick, the news id at the start, where to reply.
    waiting: Vec<(u64, u32, std::sync::mpsc::Sender<String>)>,
}

impl AgentLink {
    fn serve(&mut self, s: &mut Session) {
        use crate::agent::{Outcome, handle_line};
        let company = self.company;
        s.sim.ensure_company(company).agent = true;
        // A burst of requests at most per frame, so a chatty agent can't stall it.
        for _ in 0..64 {
            let Ok(msg) = self.rx.try_recv() else { break };
            match handle_line(&mut s.sim, &s.world, company, &msg.line) {
                Outcome::Now(r) => {
                    let _ = msg.reply.send(r.line());
                }
                Outcome::WaitUntil(t) => {
                    let since = s.sim.news.last().map_or(0, |n| n.id);
                    self.waiting.push((t, since, msg.reply));
                }
            }
        }
        let now = s.sim.tick;
        self.waiting.retain(|(t, since, reply)| {
            if *t > now {
                return true;
            }
            let r = crate::headless::waited(&s.sim, company, *since);
            let _ = reply.send(r.line());
            false
        });
    }
}
