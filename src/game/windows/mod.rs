//! Windows over the middle of the screen: Assets (everything the company owns),
//! Industries (how each is served) and the Timetable (make and edit routes, buy vehicles for them).
//!
//! Each window is built as a `Sheet`, a flat list of things to draw, some of
//! them clickable. Drawing and hit-testing both build the same sheet, so they
//! always agree.
//!
//! To add a window: a `WindowKind` id, a `Window` variant for its state, a file
//! here with its `WindowDef`, and a line in `WINDOWS`.

use super::*;
use crate::sim::command::Command as SimCommand;
use crate::sim::industry::Cargo;
use crate::sim::rail::CarKind;
use crate::sim::routes::RouteId;
use crate::sim::stations::StationId;
use crate::sim::vehicles::VehicleId;

mod assets;
mod industries;
mod timetable;

pub(super) use assets::pick_route;
pub(super) use timetable::Timetable;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum WindowKind {
    Timetable,
    Assets,
    Industries,
}

/// Every window, in toolbar order.
pub(super) static WINDOWS: &[WindowDef] = &[timetable::WINDOW, assets::WINDOW, industries::WINDOW];

/// What a window is and does.
pub(super) struct WindowDef {
    pub(super) kind: WindowKind,
    pub(super) name: &'static str,
    /// The key that opens and closes it, and its label.
    pub(super) key: Key,
    pub(super) key_label: &'static str,
    /// The toolbar tooltip.
    pub(super) hint: &'static str,
    pub(super) icon: Icon,
    /// The window as it opens.
    pub(super) open: fn(&Session) -> Window,
    /// Builds its sheet, for drawing and clicking.
    pub(super) sheet: fn(&Session, &Layout, &Window) -> Sheet,
    /// Carries out its own clicks (those not shared by every window); returns
    /// a message for the status line.
    pub(super) click: fn(&mut Session, Click) -> Option<String>,
}

impl WindowKind {
    /// Every window, in toolbar order.
    pub(super) fn all() -> impl Iterator<Item = WindowKind> {
        WINDOWS.iter().map(|w| w.kind)
    }

    pub(super) fn def(self) -> &'static WindowDef {
        WINDOWS
            .iter()
            .find(|w| w.kind == self)
            .expect("every window is in WINDOWS")
    }

    /// Its place on the toolbar after the tools, from 0.
    pub(super) fn index(self) -> usize {
        WindowKind::all().position(|k| k == self).unwrap()
    }

    pub(super) fn name(self) -> &'static str {
        self.def().name
    }

    pub(super) fn key(self) -> &'static str {
        self.def().key_label
    }

    pub(super) fn hint(self) -> &'static str {
        self.def().hint
    }

    pub(super) fn icon(self) -> Icon {
        self.def().icon
    }

    /// The window a key opens, if any.
    pub(super) fn for_key(key: Key) -> Option<WindowKind> {
        WINDOWS.iter().find(|w| w.key == key).map(|w| w.kind)
    }
}

/// An open window and its state.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(super) enum Window {
    /// `moving`: picking a new route for this vehicle.
    Assets {
        scroll: usize,
        moving: Option<VehicleId>,
    },
    Timetable(Timetable),
    Industries {
        scroll: usize,
    },
}

impl Window {
    pub(super) fn kind(&self) -> WindowKind {
        match self {
            Window::Assets { .. } => WindowKind::Assets,
            Window::Timetable(_) => WindowKind::Timetable,
            Window::Industries { .. } => WindowKind::Industries,
        }
    }

    fn scroll_mut(&mut self) -> &mut usize {
        match self {
            Window::Assets { scroll, .. } => scroll,
            Window::Timetable(t) => &mut t.scroll,
            Window::Industries { scroll } => scroll,
        }
    }
}

/// Something clickable in a window.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Click {
    Close,
    /// Open a route in the timetable.
    OpenRoute(RouteId),
    NewRoute,
    /// Select a vehicle or stop and go to it.
    Vehicle(VehicleId),
    Stop(StationId),
    /// Select an industry and go to it.
    Industry(crate::sim::industry::IndustryId),
    AddStop(StationId),
    RemoveStop(usize),
    MoveUp(usize),
    MoveDown(usize),
    Save,
    BuyBus,
    /// Cycle which make of this kind the next purchase is.
    NextModel(crate::sim::vehicles::VehicleKind),
    BuyTruck(Cargo),
    /// A tram for a route of stops on tram track.
    BuyTram,
    /// Train buying: open the consist builder, add or remove a car, buy, go back.
    BuildTrain,
    AddCar(CarKind),
    RemoveCar(usize),
    BuyTrain,
    CloseTrain,
    DeleteRoute,
    /// Turn "load until full" on or off at the route's `i`th stop.
    WaitFull(usize),
    /// Pick a new route for a vehicle; move it to this route; stop picking.
    PickRoute(VehicleId),
    MoveTo(RouteId),
    CancelMove,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Normal,
    /// Selected or recommended.
    Active,
    Danger,
    /// Shown but does nothing.
    Off,
}

/// One cell of a row: text at an x offset, right-aligned to it if `right`.
struct Cell {
    x: i32,
    text: String,
    color: u32,
    right: bool,
}

enum Item {
    Text {
        x: i32,
        y: i32,
        text: String,
        scale: f32,
        color: u32,
    },
    Fill {
        r: Rect,
        color: u32,
    },
    Button {
        r: Rect,
        label: String,
        click: Click,
        tone: Tone,
    },
    /// A full-width list row, clickable when it has a click.
    Row {
        r: Rect,
        click: Option<Click>,
        cells: Vec<Cell>,
        selected: bool,
    },
}

pub(super) struct Sheet {
    pub(super) rect: Rect,
    items: Vec<Item>,
    /// Where the mouse wheel scrolls, and how far it can.
    pub(super) scroll_area: Option<Rect>,
    pub(super) max_scroll: usize,
}

/// `text` cut to fit `w` pixels, with ".." if cut.
fn fit(text: &str, w: i32, scale: f32) -> String {
    if font::text_width(text, scale) as i32 <= w {
        return text.to_string();
    }
    let mut t: String = text.to_string();
    while !t.is_empty() && font::text_width(&format!("{t}.."), scale) as i32 > w {
        t.pop();
    }
    format!("{}..", t.trim_end())
}

impl Sheet {
    fn new(rect: Rect) -> Self {
        Self {
            rect,
            items: Vec::new(),
            scroll_area: None,
            max_scroll: 0,
        }
    }

    fn text(&mut self, x: i32, y: i32, text: impl Into<String>, scale: f32, color: u32) {
        self.items.push(Item::Text {
            x,
            y,
            text: text.into(),
            scale,
            color,
        });
    }

    fn button(&mut self, r: Rect, label: impl Into<String>, click: Click, tone: Tone) {
        self.items.push(Item::Button {
            r,
            label: label.into(),
            click,
            tone,
        });
    }

    /// The clickable thing under a point.
    pub(super) fn click_at(&self, x: f32, y: f32) -> Option<Click> {
        self.items.iter().rev().find_map(|i| match i {
            Item::Button { r, click, tone, .. } if *tone != Tone::Off && inside(*r, x, y) => {
                Some(*click)
            }
            Item::Row {
                r, click: Some(c), ..
            } if inside(*r, x, y) => Some(*c),
            _ => None,
        })
    }

    fn draw(&self, canvas: &mut Canvas, l: &Layout, alpha: u8, hovered: Option<Click>) {
        panel(canvas, l, self.rect, alpha.max(245));
        for item in &self.items {
            match item {
                Item::Text {
                    x,
                    y,
                    text,
                    scale,
                    color,
                } => canvas.text_f(*x, *y, text, *scale, *color),
                Item::Fill { r, color } => canvas.fill_rect(r.0, r.1, r.2, r.3, *color),
                Item::Button {
                    r,
                    label,
                    click,
                    tone,
                } => {
                    let hot = hovered == Some(*click) && *tone != Tone::Off;
                    let bg = match tone {
                        Tone::Active => shade(ACCENT, if hot { 0.6 } else { 0.45 }),
                        _ if hot => shade(BACKGROUND, 2.8),
                        _ => shade(BACKGROUND, 1.9),
                    };
                    canvas.fill_rect(r.0, r.1, r.2, r.3, bg);
                    let ink = match tone {
                        Tone::Normal => TEXT,
                        Tone::Active => ACCENT,
                        Tone::Danger => NEGATIVE,
                        Tone::Off => shade(DIM, 0.7),
                    };
                    let s = l.text * 0.9;
                    let label = fit(label, r.2 - l.t(4), s);
                    let tw = font::text_width(&label, s) as i32;
                    let ty = r.1 + (r.3 - font::cap_height(s)) / 2;
                    canvas.text_f(r.0 + (r.2 - tw) / 2, ty, &label, s, ink);
                }
                Item::Row {
                    r,
                    click,
                    cells,
                    selected,
                } => {
                    if *selected {
                        canvas.fill_rect(r.0, r.1, r.2, r.3, shade(ACCENT, 0.3));
                    } else if click.is_some() && hovered == *click {
                        canvas.fill_rect(r.0, r.1, r.2, r.3, shade(BACKGROUND, 2.4));
                    }
                    let ty = r.1 + (r.3 - font::cap_height(l.text)) / 2;
                    for c in cells {
                        let x = if c.right {
                            r.0 + c.x - font::text_width(&c.text, l.text) as i32
                        } else {
                            r.0 + c.x
                        };
                        canvas.text_f(x, ty, &c.text, l.text, c.color);
                    }
                }
            }
        }
    }
}

fn cell(x: i32, text: impl Into<String>, color: u32) -> Cell {
    Cell {
        x,
        text: text.into(),
        color,
        right: false,
    }
}

fn cell_r(x: i32, text: impl Into<String>, color: u32) -> Cell {
    Cell {
        x,
        text: text.into(),
        color,
        right: true,
    }
}

fn money_color(v: i64) -> u32 {
    match v {
        0 => DIM,
        v if v < 0 => NEGATIVE,
        _ => POSITIVE,
    }
}

impl Layout {
    /// A window's rectangle: most of the screen between the top bar and toolbar.
    pub(super) fn window_rect(&self) -> Rect {
        let top = self.top_h() + self.margin * 2;
        let bottom = self.toolbar_rect().1 - self.margin * 2 - self.t(40);
        let w = self.t(600).min(self.w as i32 - self.margin * 4);
        let h = self.t(380).min(bottom - top);
        ((self.w as i32 - w) / 2, top, w, h)
    }
}

impl Session {
    /// The open window, built for drawing or clicking.
    pub(super) fn sheet(&self, l: &Layout) -> Option<Sheet> {
        let w = self.window.as_ref()?;
        Some((w.kind().def().sheet)(self, l, w))
    }

    /// A window's title bar: the name, and a close button with its key.
    fn title(&self, sheet: &mut Sheet, l: &Layout, kind: WindowKind) {
        let (x, y, w, _) = sheet.rect;
        let pad = l.t(8);
        sheet.text(x + pad, y + l.t(9), kind.name(), l.text * 1.1, ACCENT);
        let bw = l.t(80);
        sheet.button(
            (x + w - pad - bw, y + l.t(6), bw, l.t(14)),
            format!("CLOSE [{}]", kind.key()),
            Click::Close,
            Tone::Normal,
        );
    }

    /// Carries out a click in a window; returns a message for the status line.
    pub(super) fn window_click(&mut self, c: Click) -> Option<String> {
        match c {
            Click::Close => self.window = None,
            Click::OpenRoute(id) => {
                self.window = Some(Window::Timetable(Timetable::open(&self.sim, id)));
            }
            Click::NewRoute => self.window = Some(Window::Timetable(Timetable::new_route(None))),
            Click::Vehicle(id) => {
                let tile = self.sim.vehicle(id).map(|v| self.sim.vehicle_tile(v));
                self.selected = Some(Selection::Vehicle(id));
                self.window = None;
                if let Some(t) = tile {
                    self.jump_to(t);
                }
            }
            Click::Stop(id) => {
                let tile = self.sim.station(id).map(|s| s.tile);
                self.selected = Some(Selection::Station(id));
                self.window = None;
                if let Some(t) = tile {
                    self.jump_to(t);
                }
            }
            Click::Industry(id) => {
                let centre = self.sim.industry(id).map(|i| {
                    let c = i.center();
                    (c[0] as u32, c[1] as u32)
                });
                self.selected = Some(Selection::Industry(id));
                self.window = None;
                if let Some(t) = centre {
                    self.jump_to(t);
                }
            }
            c => {
                let kind = self.window.as_ref()?.kind();
                return (kind.def().click)(self, c);
            }
        }
        None
    }

    /// Opens a window, or closes it if it is the one open.
    pub(super) fn toggle_window(&mut self, kind: WindowKind) {
        if self.window.as_ref().map(Window::kind) == Some(kind) {
            self.window = None;
            return;
        }
        self.window = Some((kind.def().open)(self));
    }

    /// The mouse wheel over a window's list; true if it scrolled it.
    pub(super) fn scroll_window(&mut self, l: &Layout, x: f32, y: f32, lines: f32) -> bool {
        let Some(sheet) = self.sheet(l) else {
            return false;
        };
        if !inside(sheet.rect, x, y) {
            return false;
        }
        let w = self.window.as_mut().expect("a sheet means a window");
        let s = w.scroll_mut();
        let steps = lines.abs().ceil() as usize * 3;
        *s = if lines > 0.0 {
            (*s).min(sheet.max_scroll).saturating_sub(steps)
        } else {
            (*s + steps).min(sheet.max_scroll)
        };
        true
    }
}

impl Game {
    pub(super) fn draw_window(&self, canvas: &mut Canvas, s: &Session, l: &Layout, alpha: u8) {
        let Some(sheet) = s.sheet(l) else { return };
        let hovered = match self.button_at(self.mouse.0, self.mouse.1) {
            Some(UiButton::Click(c)) => Some(c),
            _ => None,
        };
        sheet.draw(canvas, l, alpha, hovered);
    }
}

/// What a vehicle is doing, in a few words.
pub(super) fn vehicle_status(sim: &crate::sim::Sim, v: &crate::sim::vehicles::Vehicle) -> String {
    use crate::sim::rail::TrainStatus;
    use crate::sim::vehicles::{Carries, State};
    let stop = sim
        .station(v.target())
        .map_or("?".to_string(), |s| s.name.clone());
    if v.breakdown > 0 {
        return "BROKEN DOWN".to_string();
    }
    if let Some(view) = sim.train_view(v) {
        return match view.status {
            TrainStatus::AtStop => format!("AT {stop}"),
            TrainStatus::Running => format!("TO {stop}"),
            TrainStatus::WaitingAtSignal => "WAITING AT A SIGNAL".to_string(),
            TrainStatus::WaitingForTrack => "WAITING FOR TRACK".to_string(),
            TrainStatus::NoRoute => format!("NO TRACK TO {stop}"),
        };
    }
    match v.state {
        State::Driving => format!("TO {stop}"),
        State::Loading(_) => format!("AT {stop}"),
        // Where it waits shows in its route (and on the map).
        State::Waiting => match v.carries() {
            Carries::Passengers => "WAITING FOR PASSENGERS".to_string(),
            Carries::Cargo(c) => format!("WAITING FOR {}", c.name()),
        },
        State::Lost(_) => format!("NO ROAD TO {stop}"),
    }
}

/// The window open over the middle of the screen.
pub(super) const WINDOW: PanelDef = PanelDef {
    draw: |g, c, s, l, x| {
        if !x.preview {
            g.draw_window(c, s, l, x.alpha);
        }
    },
    redraw_key: |_, s, h| {
        s.window.hash(h);
        if s.window.is_some() {
            (s.sim.version, s.sim.day(), s.sim.company(PLAYER).money).hash(h);
        }
    },
    covers: |_, s, l, x, y| s.window.is_some() && inside(l.window_rect(), x, y),
};
