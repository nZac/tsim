//! Game state and logic, independent of the windowing layer so it can be tested headless.

use crate::render::camera::Camera;
use crate::save::{self, SaveData, SaveEntry};
use crate::settings::{self, FIELDS, Settings};
use crate::sim::Sim;
use crate::sim::clock::Clock;
use crate::sim::company::PLAYER;
use crate::sim::economy::{fmt_money, fmt_money_short};
use crate::ui::font;
use crate::ui::gfx::{Canvas, shade};
use crate::ui::icons::Icon;
use crate::world::{
    self, DEFAULT_SIZE_STEP, DEFAULT_WATER_STEP, SIZES, Terrain, WATER_PCTS, World,
};
use std::collections::HashSet;

mod input;
mod inspector;
mod news;
#[cfg(test)]
mod tests;
mod tools;
mod ui;
mod window;

use inspector::*;
use tools::*;
use ui::*;
use window::*;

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
    /// The debug drawer on the right is open.
    debug_open: bool,
    /// The keyboard-shortcuts tooltip is open.
    help_open: bool,
    /// The finances panel is open.
    finance_open: bool,
    tools: ToolState,
    popups: Vec<Popup>,
    /// What the inspector panel shows.
    selected: Option<Selection>,
    /// The point on the ground under the mouse (x, z), if any.
    hover_point: Option<[f32; 2]>,
    /// The camera follows this vehicle.
    follow: Option<crate::sim::vehicles::VehicleId>,
    preview_cache: std::cell::RefCell<Option<(u64, Option<Preview>)>>,
    news_open: bool,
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
    fn new(world: World, rivals: usize) -> Self {
        let mut camera = Camera::centered(world.size);
        let sim = Sim::new(&world, rivals);
        // Start over the town nearest the middle, close enough to see its streets.
        let mid = (world.size / 2, world.size / 2);
        match sim.nearest_town(mid) {
            Some((id, _)) => {
                let c = sim.towns[id as usize].center;
                (camera.x, camera.y) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
                camera.zoom = 0.9;
            }
            None => {
                camera.zoom = 0.4; // far enough out to see the shape of the land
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
            debug_open: false,
            help_open: false,
            finance_open: false,
            tools: ToolState::new(),
            popups: Vec::new(),
            selected: None,
            hover_point: None,
            follow: None,
            preview_cache: std::cell::RefCell::new(None),
            news_open: false,
            news_seen: 0,
            ticker: None,
            window: None,
        }
    }
}

/// Choices on the new-world screen.
struct NewWorldOpts {
    sel: usize,
    terrain: Terrain,
    size_step: usize,
    water_step: usize,
    seed: u64,
    rivals: usize,
}

impl NewWorldOpts {
    fn new() -> Self {
        Self {
            sel: 5, // Generate
            terrain: Terrain::Generated,
            size_step: DEFAULT_SIZE_STEP,
            water_step: DEFAULT_WATER_STEP,
            seed: world::random_seed(),
            rivals: DEFAULT_RIVALS,
        }
    }
}

/// Built-in rival companies in a new world, by default and at most.
pub const DEFAULT_RIVALS: usize = 2;
pub const MAX_RIVALS: usize = 3;

const NEW_WORLD_ROWS: usize = 7; // terrain, size, water, seed, rivals, generate, back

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
}

impl Game {
    pub fn new() -> Self {
        Self {
            screen: Screen::Main { sel: 0 },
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
    ) {
        let world = match terrain {
            Terrain::Generated => World::generate(seed, size_step, water_step),
            Terrain::Flat => World::flat_new(seed, size_step),
        };
        self.screen = Screen::Play(Session::new(world, rivals));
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
        );
    }

    /// Typed text; only the seed field on the new-world screen listens (hex digits).
    pub fn text_input(&mut self, text: &str) {
        if let Screen::NewWorld(o) = &mut self.screen
            && o.sel == 3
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
            outline_width: self.settings.frac(4),
            shadows: self.settings.frac(5),
            overlay,
            ghost: None,
            dynamic: Some(self.vehicle_mesh(s)),
        })
    }

    /// Every bus, where it is between the last tick and the next.
    fn vehicle_mesh(&self, s: &Session) -> crate::render::structures::MeshBuf {
        let mut buf = crate::render::structures::MeshBuf::default();
        let alpha = s.clock.alpha();
        for v in &s.sim.vehicles {
            let (p, heading) = crate::sim::Sim::vehicle_pose(v, alpha);
            let color = s.sim.company(v.owner).color;
            let selected = s.selected == Some(Selection::Vehicle(v.id));
            match v.freight {
                Some(c) => crate::render::structures::truck(
                    &mut buf,
                    &s.world,
                    p,
                    heading,
                    color,
                    c.color(),
                    v.passengers() as f32 / v.capacity as f32,
                    selected,
                ),
                None => {
                    crate::render::structures::bus(&mut buf, &s.world, p, heading, color, selected)
                }
            }
        }
        buf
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

    /// A hash of everything `draw` depends on, so callers can skip redrawing an
    /// unchanged UI. Must include every value that influences the picture.
    pub fn ui_state(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &self.screen {
            Screen::Main { sel } => (0u8, *sel).hash(&mut h),
            Screen::NewWorld(o) => (
                3u8,
                o.sel,
                o.terrain == Terrain::Flat,
                o.size_step,
                o.water_step,
                o.seed,
            )
                .hash(&mut h),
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
        if let Some(s) = self.session() {
            (
                s.sim.day(),
                s.clock.speed,
                s.finance_open,
                s.sim.company(PLAYER).money,
                s.sim.company(PLAYER).opinion,
            )
                .hash(&mut h);
        }
        if let Screen::Play(s) = &self.screen {
            (s.tools.tool, s.tools.anchor, s.tools.pressed, s.selected).hash(&mut h);
            s.window.hash(&mut h);
            // Labels float over the world, so they move with the camera.
            (
                (s.camera.x * 8.0) as i32,
                (s.camera.y * 8.0) as i32,
                (s.camera.angle * 200.0) as i32,
                (s.camera.focus_y * 8.0) as i32,
                s.sim.version,
                s.sim.day(),
                s.follow,
                s.news_open,
                s.ticker.map(|t| t.0),
                s.sim.news.last().map(|n| n.id),
            )
                .hash(&mut h);
            if let Some(Selection::Vehicle(id)) = s.selected
                && let Some(v) = s.sim.vehicle(id)
            {
                (
                    v.passengers(),
                    v.next,
                    format!("{:?}", v.state).len(),
                    v.profit_this_year,
                )
                    .hash(&mut h);
            }
            if let Some(p) = s.preview() {
                (p.title, p.detail, p.ok).hash(&mut h);
                ((self.mouse.0 / 4.0) as i32, (self.mouse.1 / 4.0) as i32).hash(&mut h);
            }
            for p in &s.popups {
                ((p.age * 30.0) as i32, p.tile).hash(&mut h);
                // Popups float in the world, so they move with the camera.
                ((s.camera.x * 20.0) as i32, (s.camera.y * 20.0) as i32).hash(&mut h);
            }
            self.button_at(self.mouse.0, self.mouse.1).hash(&mut h);
            if s.debug_open {
                ((s.camera.x * 10.0) as i32, (s.camera.y * 10.0) as i32).hash(&mut h);
            }
        }
        h.finish()
    }
}

fn save_session(s: &Session) -> String {
    let data = SaveData {
        world: s.world.clone(),
        camera: s.camera.clone(),
        sim: s.sim.clone(),
    };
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
