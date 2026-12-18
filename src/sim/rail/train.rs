//! A train as data: its consist, where it is on the track, and the motion
//! maths. Nothing here touches the `Sim`; `trains.rs` runs it (reservations,
//! planning, stops, money). The design is in `docs/ai/rail.md` ("Trains").
//!
//! # Where a train is
//!
//! `trail` is a list of `TrackNode`s (tile, heading on arrival): the tiles the
//! train's body covers, then the planned route ahead. Distances are metres
//! along the trail from `trail[0]`'s centre: node `i` is at `dists()[i]`
//! (links are centre to centre: 1 tile straight, 1.41 diagonal). `head` is
//! the front of the locomotive; the body reaches back `length_m()` from it.
//! Tiles are the unit of reservation: a node's tile is occupied from its
//! entry port to its exit port, half a link either side of its centre.
//!
//! Drawing and `Vehicle::pos` read `point_at`, which follows the same
//! quadratic pieces as the track (`render::models::rail::piece_spine`):
//! from a node's tile centre half a link to the port, then half a link into
//! the next tile.

use super::graph::{TrackNode, octile_m};
use super::{Dir8, RailState, TrackKind, step8};
use crate::sim::economy::*;
use crate::sim::grid::Tile;
use crate::sim::industry::Cargo;
use crate::sim::path::Graph;
use crate::sim::vehicles::{Carries, Load, VehicleKind};
use crate::world::{Scale, TIME_SCALE};
use serde::{Deserialize, Serialize};

/// Locomotive length in metres.
pub const LOCO_LEN_M: f32 = 18.0;
/// Coach or wagon length in metres.
pub const CAR_LEN_M: f32 = 20.0;
/// Most cars behind a locomotive.
pub const MAX_CARS: usize = 12;

/// Real seconds one tick stands for: a tick is one game hour, which
/// `TIME_SCALE` squeezes into this many seconds of real motion. A train with
/// real speeds (m/s) and accelerations (m/s^2) moves `speed * DT_S` metres a
/// tick, which is exactly `km/h / TIME_SCALE`.
pub const DT_S: f32 = 3600.0 / TIME_SCALE;
/// Acceleration and service braking in m/s^2 (a light diesel train).
pub const ACCEL: f32 = 1.0;
pub const BRAKE: f32 = 1.2;
/// Speed through a 45 degree curve, km/h. Pieces are tight (about 2.4 tiles
/// radius), so trains crawl round them.
pub const CURVE_KMH: f32 = 45.0;
/// Speed through a 90 degree street corner (tram track only), km/h.
pub const CORNER_KMH: f32 = 12.0;
/// A streetcar's length in metres: one articulated car, no locomotive.
pub const TRAM_LEN_M: f32 = 16.0;
/// Uphill, top speed falls by this much per unit of grade (rise over run),
/// down to `CLIMB_MIN_KMH`.
pub const CLIMB_LOSS: f32 = 2.0;
pub const CLIMB_MIN_KMH: f32 = 20.0;

/// Monorail lengths in metres: the driving car and each passenger car.
pub const MONO_LOCO_LEN_M: f32 = 15.0;
pub const MONO_CAR_LEN_M: f32 = 15.0;
/// A monorail is the fixed set of its driving car and this many cars.
pub const MONO_CARS: usize = 3;
/// Monorail top speed, acceleration, braking (m/s^2), curve speed and
/// climbing loss: lighter and grippier than a diesel train, so it accelerates
/// harder, rounds the 45 degree pieces faster and slows less on grades.
pub const MONO_SPEED_KMH: f32 = 110.0;
pub const MONO_ACCEL: f32 = 1.5;
pub const MONO_BRAKE: f32 = 1.4;
pub const MONO_CURVE_KMH: f32 = 70.0;
pub const MONO_CLIMB_LOSS: f32 = 1.0;

/// What a train car is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarKind {
    /// Carries passengers.
    Coach,
    /// Carries tonnes of one cargo.
    Wagon(Cargo),
    /// A monorail passenger car (monorail trains are a fixed set of these).
    Monorail,
    /// A streetcar: a self-powered passenger car, the only car of a tram.
    Tram,
}

/// Coaches and wagons, for prices.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CarClass {
    Coach,
    Wagon,
    Monorail,
    /// Priced as the tram vehicle itself, so nothing extra.
    Tram,
}

impl CarClass {
    pub fn price(self) -> Money {
        match self {
            CarClass::Coach => COACH_PRICE,
            CarClass::Wagon => WAGON_PRICE,
            CarClass::Monorail => MONO_CAR_PRICE,
            CarClass::Tram => 0,
        }
    }

    pub fn running(self) -> Money {
        match self {
            CarClass::Coach => COACH_RUNNING,
            CarClass::Wagon => WAGON_RUNNING,
            CarClass::Monorail => MONO_CAR_RUNNING,
            CarClass::Tram => 0,
        }
    }
}

impl CarKind {
    pub fn class(self) -> CarClass {
        match self {
            CarKind::Coach => CarClass::Coach,
            CarKind::Wagon(_) => CarClass::Wagon,
            CarKind::Monorail => CarClass::Monorail,
            CarKind::Tram => CarClass::Tram,
        }
    }

    pub fn carries(self) -> Carries {
        match self {
            CarKind::Coach | CarKind::Monorail => Carries::Passengers,
            CarKind::Wagon(c) => Carries::Cargo(c),
            CarKind::Tram => Carries::Passengers,
        }
    }

    /// Passengers or tonnes it holds.
    pub fn capacity(self) -> u32 {
        match self {
            CarKind::Coach => COACH_CAPACITY,
            CarKind::Wagon(_) => WAGON_CAPACITY,
            CarKind::Monorail => MONO_CAR_CAPACITY,
            CarKind::Tram => TRAM_CAPACITY,
        }
    }

    /// What it is good for, km/h.
    pub fn speed_kmh(self) -> f32 {
        match self {
            CarKind::Coach => 110.0,
            CarKind::Wagon(_) => 80.0,
            CarKind::Monorail => MONO_SPEED_KMH,
            CarKind::Tram => TRAM_SPEED_KMH,
        }
    }

    #[allow(dead_code)] // rail-ui
    pub fn name(self) -> &'static str {
        match self {
            CarKind::Coach => "COACH",
            CarKind::Wagon(_) => "WAGON",
            CarKind::Monorail => "MONORAIL CAR",
            CarKind::Tram => "TRAM",
        }
    }

    /// Length in metres.
    pub fn length_m(self) -> f32 {
        match self {
            CarKind::Monorail => MONO_CAR_LEN_M,
            CarKind::Tram => TRAM_LEN_M,
            _ => CAR_LEN_M,
        }
    }

    /// The track it runs on.
    pub fn track(self) -> TrackKind {
        match self {
            CarKind::Monorail => TrackKind::Monorail,
            CarKind::Tram => TrackKind::Tram,
            _ => TrackKind::Heavy,
        }
    }
}

/// The cars of a monorail train: always this set.
pub fn monorail_preset() -> Vec<CarKind> {
    vec![CarKind::Monorail; MONO_CARS]
}

/// One car and what is on board.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainCar {
    pub kind: CarKind,
    #[serde(default)]
    pub cargo: Vec<Load>,
}

impl TrainCar {
    pub fn new(kind: CarKind) -> Self {
        TrainCar {
            kind,
            cargo: Vec::new(),
        }
    }

    pub fn carried(&self) -> u32 {
        self.cargo.iter().map(|l| l.count).sum()
    }

    pub fn room(&self) -> u32 {
        self.kind.capacity().saturating_sub(self.carried())
    }
}

/// Where one car is: for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarPose {
    /// `None` for the locomotive.
    pub kind: Option<CarKind>,
    /// Centre, in tiles, and heading in radians (atan2 of z and x).
    pub pos: [f32; 2],
    pub heading: f32,
    pub length_m: f32,
    /// Share full, 0..1 (0 for the locomotive).
    pub load: f32,
}

/// A train's saved state: consist and motion. It lives in `Vehicle::train`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Train {
    /// The cars behind the locomotive, front to back.
    pub cars: Vec<TrainCar>,
    /// The track it covers and plans to run: see the module docs.
    pub trail: Vec<TrackNode>,
    /// Metres of the front, and a tick ago (for smooth drawing).
    pub head: f32,
    pub prev_head: f32,
    /// m/s.
    pub speed: f32,
    /// Index into `trail` of the last node whose tile is reserved.
    pub reserved: usize,
    /// Nodes before this index are behind the tail: their tiles are let go.
    pub cleared: usize,
    /// Whether the trail ends at the stop it is heading for.
    pub dest: bool,
    /// It wanted more track and couldn't get it (shown as waiting).
    #[serde(default)]
    pub blocked: bool,
    /// The make of its locomotive (or tram): `VehicleKind::model`.
    #[serde(default)]
    pub model: u8,
    /// Blocks held through block signals it crossed, while it is in them.
    #[serde(default)]
    pub blocks: Vec<Vec<Tile>>,
    /// Rail layer version last checked against the trail (not saved).
    #[serde(skip)]
    pub seen_rail: u64,
}

/// Two trails' worth of how a train compares with the track: see `check`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    Ok,
    /// The planned route ahead (past what is reserved) is gone.
    Replan,
    /// Track under or reserved ahead of the train is gone.
    Wreck,
}

impl Train {
    pub fn new(cars: &[CarKind]) -> Train {
        Train {
            cars: cars.iter().map(|&k| TrainCar::new(k)).collect(),
            ..Train::default()
        }
    }

    /// A streetcar: its one car is the whole vehicle, with no locomotive.
    pub fn is_tram(&self) -> bool {
        self.cars.first().is_some_and(|c| c.kind == CarKind::Tram)
    }

    /// The track it runs on: a monorail's cars are monorail cars.
    pub fn track(&self) -> TrackKind {
        self.cars
            .first()
            .map_or(TrackKind::Heavy, |c| c.kind.track())
    }

    /// Length of the locomotive (or driving car), metres.
    pub fn loco_len_m(&self) -> f32 {
        match self.track() {
            TrackKind::Monorail => MONO_LOCO_LEN_M,
            // A tram is its one car: no locomotive.
            TrackKind::Tram => 0.0,
            _ => LOCO_LEN_M,
        }
    }

    /// Acceleration, service braking (m/s^2), speed through a 45 degree
    /// curve (km/h) and speed lost climbing, for this kind of train.
    fn dynamics(&self) -> (f32, f32, f32, f32) {
        match self.track() {
            TrackKind::Monorail => (MONO_ACCEL, MONO_BRAKE, MONO_CURVE_KMH, MONO_CLIMB_LOSS),
            _ => (ACCEL, BRAKE, CURVE_KMH, CLIMB_LOSS),
        }
    }

    /// Locomotive and cars, nose to tail.
    pub fn length_m(&self) -> f32 {
        self.loco_len_m() + self.cars.iter().map(|c| c.kind.length_m()).sum::<f32>()
    }

    /// Top speed in m/s: the slowest part.
    pub fn top_speed(&self) -> f32 {
        let kind = if self.track() == TrackKind::Tram {
            VehicleKind::Tram
        } else {
            VehicleKind::Train
        };
        let pct = kind.model(self.model).speed_pct as f32 / 100.0;
        let loco = match self.track() {
            TrackKind::Monorail => MONO_SPEED_KMH,
            TrackKind::Tram => TRAM_SPEED_KMH * pct,
            _ => LOCO_SPEED_KMH * pct,
        };
        self.cars
            .iter()
            .map(|c| c.kind.speed_kmh())
            .fold(loco, f32::min)
            / 3.6
    }

    pub fn speed_kmh(&self) -> f32 {
        self.speed * 3.6
    }

    /// Passengers and tonnes on board, and what all the cars hold.
    pub fn carried(&self) -> u32 {
        self.cars.iter().map(|c| c.carried()).sum()
    }

    pub fn capacity(&self) -> u32 {
        self.cars.iter().map(|c| c.kind.capacity()).sum()
    }

    /// Whether any car has room.
    pub fn has_room(&self) -> bool {
        self.cars.iter().any(|c| c.room() > 0)
    }

    /// Distances in metres of every trail node from the first.
    pub fn dists(&self, scale: Scale) -> Vec<f32> {
        let mut d = Vec::with_capacity(self.trail.len());
        let mut at = 0.0;
        for (i, n) in self.trail.iter().enumerate() {
            if i > 0 {
                at += scale.metres(n.1.length());
            }
            d.push(at);
        }
        d
    }

    /// Half the link from node `i` to the next, in metres: from its centre
    /// to its exit port (0 for the last node).
    pub fn half_out(&self, scale: Scale, i: usize) -> f32 {
        self.trail
            .get(i + 1)
            .map_or(0.0, |n| scale.metres(n.1.length()) / 2.0)
    }

    /// The index of the node whose tile the front is in.
    pub fn front_index(&self, scale: Scale, d: &[f32]) -> usize {
        (0..self.trail.len())
            .find(|&i| i + 1 == self.trail.len() || self.head <= d[i] + self.half_out(scale, i))
            .unwrap_or(0)
    }

    /// How far the front may go: the centre of the last node if all of the
    /// trail is reserved, else the exit port of the last reserved node.
    pub fn limit(&self, scale: Scale, d: &[f32]) -> f32 {
        let r = self.reserved.min(self.trail.len().saturating_sub(1));
        if r + 1 >= self.trail.len() {
            d[r]
        } else {
            d[r] + self.half_out(scale, r)
        }
    }

    /// Whether it has got to the end of its trail and stopped.
    pub fn at_end(&self, scale: Scale) -> bool {
        let d = self.dists(scale);
        let Some(&last) = d.last() else { return false };
        self.reserved + 1 >= self.trail.len() && self.head >= last - 0.01 && self.speed < 0.05
    }

    // ---- motion ----

    /// The speed it may have now, in m/s: top speed, but slow enough to stop
    /// at `stop_at` (metres) and to take every curve and climb ahead (and
    /// under the body) at its limit. `climb` gives the grade of the link
    /// from a tile in a direction (rise over run, uphill positive).
    pub fn speed_cap(&self, d: &[f32], stop_at: f32, climb: &dyn Fn(Tile, Dir8) -> f32) -> f32 {
        let top = self.top_speed();
        let (_, brake, curve_kmh, climb_loss) = self.dynamics();
        let room = (stop_at - self.head).max(0.0);
        let mut cap = top.min((2.0 * brake * room).sqrt());
        let tail = self.head - self.length_m();
        let n = self.trail.len();
        // Slow until `at` metres, then hold it while the body is within
        // `span` more.
        let mut slow = |limit: f32, from: f32, to: f32| {
            if to < tail {
                return;
            }
            let ahead = (from - self.head).max(0.0);
            cap = cap.min((limit * limit + 2.0 * brake * ahead).sqrt());
        };
        for i in 0..n.saturating_sub(1) {
            if d[i + 1] < tail {
                continue;
            }
            // The curve at node i: arriving one way, leaving another.
            match Dir8::turn(self.trail[i].1, self.trail[i + 1].1) {
                0 => {}
                1 => slow(curve_kmh / 3.6, d[i], d[i]),
                _ => slow(CORNER_KMH / 3.6, d[i], d[i]),
            }
            let g = climb(self.trail[i].0, self.trail[i + 1].1);
            if g > 0.0 {
                let v = (top * (1.0 - climb_loss * g)).max(CLIMB_MIN_KMH / 3.6);
                slow(v.min(top), d[i], d[i + 1]);
            }
        }
        cap.max(0.0)
    }

    /// One tick of motion towards `stop_at`: speed up or brake to the cap,
    /// then move (never past `stop_at`). Returns the metres moved.
    pub fn advance(&mut self, cap: f32, stop_at: f32) -> f32 {
        let (accel, brake, _, _) = self.dynamics();
        let v = if self.speed < cap {
            (self.speed + accel * DT_S).min(cap)
        } else {
            cap.max(self.speed - 1.5 * brake * DT_S)
        };
        let room = (stop_at - self.head).max(0.0);
        let step = v * DT_S;
        let (step, v) = if step >= room { (room, 0.0) } else { (step, v) };
        self.speed = v;
        self.head += step;
        step
    }

    // ---- geometry ----

    /// The point at `s` metres along the trail, in tiles, and the unit
    /// direction of travel there.
    pub fn point_at(&self, scale: Scale, s: f32) -> ([f32; 2], [f32; 2]) {
        let n = self.trail.len();
        if n == 0 {
            return ([0.0; 2], [1.0, 0.0]);
        }
        let d = self.dists(scale);
        let link = |i: usize| self.trail[i].1;
        let out_of = |i: usize| self.trail.get(i + 1).map_or(link(i), |n| n.1);
        if s < d[0] {
            // Behind the first node: the first half of its own piece, then
            // straight back along the way it came.
            let len = scale.metres(link(0).length());
            let u = (s - d[0]) / len;
            if u >= -0.5 {
                return piece_point(self.trail[0].0, link(0).opposite(), out_of(0), 0.5 + u);
            }
            let (p, t) = piece_point(self.trail[0].0, link(0).opposite(), out_of(0), 0.0);
            let back = scale.tiles((-0.5 - u) * len);
            return ([p[0] - t[0] * back, p[1] - t[1] * back], t);
        }
        let i = (0..n).rev().find(|&i| d[i] <= s).unwrap_or(0);
        if i + 1 == n {
            // At or past the last node: out along its heading.
            let (p, t) = piece_point(self.trail[i].0, link(i).opposite(), out_of(i), 0.5);
            let beyond = scale.tiles(s - d[i]);
            return ([p[0] + t[0] * beyond, p[1] + t[1] * beyond], t);
        }
        let l = link(i + 1);
        let u = (s - d[i]) / scale.metres(l.length());
        if u < 0.5 {
            piece_point(self.trail[i].0, link(i).opposite(), l, 0.5 + u)
        } else {
            piece_point(self.trail[i + 1].0, l.opposite(), out_of(i + 1), u - 0.5)
        }
    }

    /// Every car at front position `head` metres (the locomotive first).
    pub fn car_poses(&self, scale: Scale, head: f32) -> Vec<CarPose> {
        let mut out = Vec::with_capacity(self.cars.len() + 1);
        let mut front = head;
        let mut place = |kind: Option<CarKind>, len: f32, load: f32| {
            let (a, _) = self.point_at(scale, front);
            let (b, _) = self.point_at(scale, front - len);
            let (dx, dz) = (a[0] - b[0], a[1] - b[1]);
            out.push(CarPose {
                kind,
                pos: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                heading: dz.atan2(dx),
                length_m: len,
                load,
            });
            front -= len;
        };
        if self.loco_len_m() > 0.0 {
            place(None, self.loco_len_m(), 0.0);
        }
        for c in &self.cars {
            place(
                Some(c.kind),
                c.kind.length_m(),
                c.carried() as f32 / c.kind.capacity() as f32,
            );
        }
        out
    }

    // ---- the trail ----

    /// Compares the trail with the track: the body and what is reserved
    /// must exist (`Wreck` if not); the plan beyond may have changed
    /// (`Replan`).
    pub fn check(&self, rail: &RailState) -> Fit {
        let ok = |i: usize| {
            let (t, h) = self.trail[i];
            if i == 0 {
                rail.has(t)
            } else {
                let from = self.trail[i - 1].0;
                rail.connects(from, h) && rail.connects(t, h.opposite())
            }
        };
        let r = self.reserved.min(self.trail.len().saturating_sub(1));
        if self.trail.is_empty() || (self.cleared..=r).any(|i| !ok(i)) {
            return Fit::Wreck;
        }
        if (r + 1..self.trail.len()).any(|i| !ok(i)) {
            return Fit::Replan;
        }
        Fit::Ok
    }

    /// Takes off the planned route past what is reserved.
    pub fn truncate_plan(&mut self) {
        self.trail.truncate(self.reserved + 1);
        self.dest = false;
    }

    /// Drops trail nodes the tail has left behind, keeping coordinates
    /// relative to the new first node. Returns whether the tail passed the
    /// exit port of any node (tiles to let go).
    pub fn clear_tail(&mut self, scale: Scale) -> bool {
        let mut passed = false;
        loop {
            let tail = self.head - self.length_m();
            let d = self.dists(scale);
            let c = self.cleared;
            if c + 1 < self.trail.len() && tail >= d[c] + self.half_out(scale, c) {
                self.cleared += 1;
                passed = true;
                continue;
            }
            if self.cleared >= 1 && self.trail.len() >= 2 && tail >= d[1] {
                self.trail.remove(0);
                self.head -= d[1];
                self.prev_head -= d[1];
                self.reserved = self.reserved.saturating_sub(1);
                self.cleared -= 1;
                continue;
            }
            return passed;
        }
    }

    /// The tiles it must keep: those of the trail from `cleared`, plus every
    /// block it crossed into that it is still in.
    pub fn keep(&mut self) -> std::collections::BTreeSet<Tile> {
        let mut keep: std::collections::BTreeSet<Tile> =
            self.trail[self.cleared..].iter().map(|n| n.0).collect();
        self.blocks.retain(|b| b.iter().any(|t| keep.contains(t)));
        for b in &self.blocks {
            keep.extend(b.iter().copied());
        }
        keep
    }

    /// The train turned round on the spot: its front is where its tail was.
    /// Only for a train standing with its front at the centre of its last
    /// node; `None` otherwise.
    pub fn turned_round(&self, scale: Scale) -> Option<Train> {
        let d = self.dists(scale);
        let last = self.trail.len().checked_sub(1)?;
        if self.speed > 0.05 || (self.head - d[last]).abs() > 0.05 || self.reserved < last {
            return None;
        }
        let tail = self.head - self.length_m();
        // The node whose tile has the tail in it.
        let first = (0..=last)
            .rev()
            .find(|&i| {
                let half_in = if i == 0 {
                    0.0
                } else {
                    scale.metres(self.trail[i].1.length()) / 2.0
                };
                tail >= d[i] - half_in
            })
            .unwrap_or(0);
        let mut trail = Vec::with_capacity(last - first + 1);
        trail.push(RailState::reversed(self.trail[last]));
        for k in (first..last).rev() {
            trail.push((self.trail[k].0, self.trail[k + 1].1.opposite()));
        }
        let mut t = self.clone();
        let m = trail.len() - 1;
        t.trail = trail;
        t.head = self.length_m();
        t.prev_head = t.head;
        t.reserved = m;
        t.cleared = 0;
        t.dest = false;
        t.speed = 0.0;
        Some(t)
    }
}

/// A point on the piece of tile `t` from port `a` to port `b`, `u` of the way
/// (0 to 1), in tiles, with the unit direction of travel there. A quadratic
/// curve from one port to the other with the tile centre as its control point,
/// the same as the track is drawn.
pub fn piece_point(t: Tile, a: Dir8, b: Dir8, u: f32) -> ([f32; 2], [f32; 2]) {
    let c = [t.0 as f32 + 0.5, t.1 as f32 + 0.5];
    let port = |d: Dir8| {
        let (dx, dz) = d.offset();
        [c[0] + dx as f32 * 0.5, c[1] + dz as f32 * 0.5]
    };
    let (p0, p2) = (port(a), port(b));
    let (w0, w1, w2) = ((1.0 - u) * (1.0 - u), 2.0 * (1.0 - u) * u, u * u);
    let p = [
        w0 * p0[0] + w1 * c[0] + w2 * p2[0],
        w0 * p0[1] + w1 * c[1] + w2 * p2[1],
    ];
    let v = [
        (1.0 - u) * (c[0] - p0[0]) + u * (p2[0] - c[0]),
        (1.0 - u) * (c[1] - p0[1]) + u * (p2[1] - c[1]),
    ];
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-6);
    (p, [v[0] / l, v[1] / l])
}

/// The track as trains see it: `TrackGraph`, but a link with a signal
/// facing the other way can't be taken.
pub struct TrainGraph<'a> {
    pub rail: &'a RailState,
    pub scale: Scale,
    pub size: u32,
}

/// Extra cost of a curve, in metres.
const CURVE_M: u32 = 2;

impl TrainGraph<'_> {
    fn link_cost(&self, heading: Dir8, link: Dir8) -> u32 {
        let m = self.scale.metres(link.length()).round() as u32;
        m.max(1) + if link == heading { 0 } else { CURVE_M }
    }

    /// What a path costs, in metres (as the search counted it).
    pub fn cost_of(&self, path: &[TrackNode]) -> u32 {
        path.windows(2)
            .map(|w| self.link_cost(w[0].1, w[1].1))
            .sum()
    }
}

impl Graph for TrainGraph<'_> {
    type Node = TrackNode;

    fn edges(&self, (t, heading): TrackNode, out: &mut Vec<(TrackNode, u32)>) {
        for l in self.rail.exits(t, heading) {
            let Some(n) = step8(t, l, self.size) else {
                continue;
            };
            if self.rail.cut(t, l) && self.rail.signal((n, l)).is_none() {
                continue; // a signal faces the other way
            }
            out.push(((n, l), self.link_cost(heading, l)));
        }
    }

    fn estimate(&self, (t, _): TrackNode, (goal, _): TrackNode) -> u32 {
        octile_m(self.scale, t, goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight_train(cars: usize, len_nodes: usize) -> Train {
        let mut t = Train::new(&vec![CarKind::Coach; cars]);
        t.trail = (0..len_nodes)
            .map(|i| ((10 + i as u32, 10), Dir8::E))
            .collect();
        t.reserved = len_nodes - 1;
        t
    }

    #[test]
    fn real_speed_is_distance_per_tick() {
        // 100 km/h under TIME_SCALE covers what `VehicleSpec` says per tick.
        let per_tick = 100.0 / 3.6 * DT_S;
        assert!((per_tick - 100_000.0 / TIME_SCALE).abs() < 1e-4);
    }

    #[test]
    fn consist_limits_and_length() {
        let mut t = Train::new(&[CarKind::Coach, CarKind::Wagon(Cargo::Ore)]);
        assert_eq!(t.length_m(), LOCO_LEN_M + 2.0 * CAR_LEN_M);
        assert!((t.speed_kmh() - 0.0).abs() < 1e-6);
        assert!(
            (t.top_speed() * 3.6 - 80.0).abs() < 1e-3,
            "the wagon sets it"
        );
        assert_eq!(t.capacity(), COACH_CAPACITY + WAGON_CAPACITY);
        t.cars[0].cargo.push(Load {
            from: 1,
            count: 10,
            day: 0,
        });
        assert_eq!(t.carried(), 10);
        assert!(t.has_room());
    }

    #[test]
    fn it_accelerates_cruises_and_stops_where_told() {
        let scale = Scale::NEW;
        let mut t = straight_train(1, 40);
        t.head = 40.0;
        t.prev_head = 40.0;
        let d = t.dists(scale);
        let stop = d[39];
        let flat = |_: Tile, _: Dir8| 0.0;
        let mut peak: f32 = 0.0;
        let mut ticks = 0;
        while t.head < stop && ticks < 5000 {
            let cap = t.speed_cap(&d, stop, &flat);
            assert!(t.speed <= cap + 0.5, "speed {}", t.speed);
            t.advance(cap, stop);
            peak = peak.max(t.speed);
            ticks += 1;
        }
        assert!((t.head - stop).abs() < 1e-3, "stopped at {}", t.head);
        assert_eq!(t.speed, 0.0);
        assert!(peak > 10.0, "reached {peak} m/s");
        assert!(peak <= t.top_speed() + 1e-3);
        assert!(t.at_end(scale));
        // It took longer than the pure cruise: it had to speed up and brake.
        let cruise = (stop - 40.0) / (t.top_speed() * DT_S);
        assert!(ticks as f32 > cruise);
    }

    #[test]
    fn curves_slow_it_before_they_come() {
        let scale = Scale::NEW;
        let mut t = Train::new(&[CarKind::Coach]);
        // East for thirty tiles, then a 45 degree turn to the south-east.
        t.trail = (0..30).map(|i| ((10 + i, 10), Dir8::E)).collect();
        t.trail.push(((40, 11), Dir8::SE));
        t.trail.push(((41, 12), Dir8::SE));
        t.reserved = t.trail.len() - 1;
        let d = t.dists(scale);
        let far = 1e6;
        let flat = |_: Tile, _: Dir8| 0.0;
        t.head = d[28];
        let cap = t.speed_cap(&d, far, &flat);
        assert!(cap < CURVE_KMH / 3.6 + 2.0, "slow at the curve: {cap}");
        t.head = d[2];
        let cap = t.speed_cap(&d, far, &flat);
        assert!(cap > 20.0, "free to run, a long way off: {cap}");
        // Through the curve and past it, the body is still held to it.
        t.head = d[30] + 5.0;
        let cap = t.speed_cap(&d, far, &flat);
        assert!(cap <= CURVE_KMH / 3.6 + 1e-3, "{cap}");
    }

    #[test]
    fn climbs_slow_it() {
        let scale = Scale::NEW;
        let mut t = straight_train(1, 30);
        t.head = 60.0;
        let d = t.dists(scale);
        let flat = t.speed_cap(&d, 1e6, &|_, _| 0.0);
        let up = t.speed_cap(&d, 1e6, &|_, _| 0.2);
        assert!(up < flat, "{up} < {flat}");
        assert!(up >= CLIMB_MIN_KMH / 3.6 - 1e-3);
        let down = t.speed_cap(&d, 1e6, &|_, _| -0.2);
        assert_eq!(down, flat, "downhill is no slower");
    }

    #[test]
    fn positions_follow_the_track() {
        let scale = Scale::NEW;
        let mut t = Train::new(&[CarKind::Coach, CarKind::Coach]);
        // East along z=10 to a curve north-east at x=14.
        t.trail = vec![
            ((10, 10), Dir8::E),
            ((11, 10), Dir8::E),
            ((12, 10), Dir8::E),
            ((13, 10), Dir8::E),
            ((14, 10), Dir8::E),
            ((15, 9), Dir8::NE),
            ((16, 8), Dir8::NE),
        ];
        let d = t.dists(scale);
        // At a node's centre, on a straight piece, it is at the tile centre.
        let (p, tan) = t.point_at(scale, d[2]);
        assert!((p[0] - 12.5).abs() < 1e-4 && (p[1] - 10.5).abs() < 1e-4);
        assert!((tan[0] - 1.0).abs() < 1e-4);
        // Half a link on, at the port between tiles.
        let (p, _) = t.point_at(scale, d[2] + scale.metres(0.5));
        assert!((p[0] - 13.0).abs() < 1e-4);
        // On the curve it turns: the tangent leaves east and arrives north-east.
        let (_, a) = t.point_at(scale, d[4] - 0.5);
        let (_, b) = t.point_at(scale, d[5] + 0.5);
        assert!(a[0] > 0.8 && a[1] > -0.5, "{a:?}");
        assert!(b[1] < -0.5, "{b:?}");
        // Continuous: tiny steps never jump more than the step.
        let mut last = t.point_at(scale, 0.0).0;
        let mut s = 0.0;
        while s < d[6] {
            s += 0.25;
            let p = t.point_at(scale, s).0;
            let moved = ((p[0] - last[0]).powi(2) + (p[1] - last[1]).powi(2)).sqrt();
            assert!(
                scale.metres(moved) < 0.6,
                "jump of {} m at {s}",
                scale.metres(moved)
            );
            last = p;
        }
        // Cars are placed nose to tail.
        let poses = t.car_poses(scale, d[6]);
        assert_eq!(poses.len(), 3);
        assert!(poses[0].kind.is_none());
        assert!(poses[0].pos[0] > poses[1].pos[0]);
    }

    #[test]
    fn turning_round_swaps_the_ends() {
        let scale = Scale::NEW;
        // A train of 3 cars (78 m = 13 tiles) standing with its front at the
        // east end of a long straight.
        let mut t = Train::new(&[CarKind::Coach; 3]);
        t.trail = (0..30).map(|i| ((10 + i, 10), Dir8::E)).collect();
        let d = t.dists(scale);
        t.head = d[29];
        t.prev_head = t.head;
        t.reserved = 29;
        let r = t.turned_round(scale).expect("standing at a node");
        // Its new front is in the tile its tail was in; it now heads west.
        assert!(r.trail.iter().all(|n| n.1 == Dir8::W));
        assert_eq!(r.trail[0].0, (39, 10), "the old front tile is now the tail");
        let (p, tan) = r.point_at(scale, r.head);
        let old_tail = t.point_at(scale, t.head - t.length_m()).0;
        assert!((p[0] - old_tail[0]).abs() < 0.05 && (p[1] - old_tail[1]).abs() < 0.05);
        assert!(tan[0] < -0.9);
        assert_eq!(r.reserved, r.trail.len() - 1);
        // Moving: no.
        t.speed = 3.0;
        assert!(t.turned_round(scale).is_none());
    }

    #[test]
    fn the_tail_releases_and_the_trail_shrinks() {
        let scale = Scale::NEW;
        let mut t = Train::new(&[CarKind::Coach]);
        t.trail = (0..30).map(|i| ((10 + i, 10), Dir8::E)).collect();
        t.reserved = 29;
        let d = t.dists(scale);
        // The front at node 12: the 38 m body reaches back to about node 6.
        t.head = d[12];
        t.prev_head = t.head;
        assert!(t.clear_tail(scale), "the tail is past some exit ports");
        assert!(t.trail.len() < 30, "first nodes dropped: {}", t.trail.len());
        let (before, reserved) = (t.trail.len(), t.reserved);
        // Further on, the trail loses its first nodes and the numbers shift.
        t.head += 60.0;
        t.prev_head = t.head;
        assert!(t.clear_tail(scale));
        assert!(t.trail.len() < before);
        assert!(t.reserved < reserved);
        assert!(
            t.head - t.length_m() >= -1e-3,
            "the tail is still on the trail"
        );
        // The tiles to keep are those from `cleared` on.
        let keep = t.keep();
        assert_eq!(keep.len(), t.trail.len() - t.cleared);
    }
}
