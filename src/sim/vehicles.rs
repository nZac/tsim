//! Vehicles: buses and trucks drive their route of stops in a loop along the
//! road network, picking passengers or cargo up and dropping them off for
//! fares. Trains (`VehicleKind::Train`) share the stop-call logic here but run
//! on track (`rail/trains.rs`).

use super::Sim;
use super::command::Refusal;
use super::company::{Category, CompanyId};
use super::economy::*;
use super::industry::Cargo;
use super::rail::train::Train;
use super::roads::Tile;
use super::routes::RouteSpec;
use super::stations::{StationId, StationKind};
use crate::world::{Scale, TIME_SCALE, World};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type VehicleId = u32;

/// How far right of the road's centre line vehicles drive: the middle of a
/// 3.5 m lane (0.14 legacy tiles).
pub const LANE_OFFSET_M: f32 = 1.68;

/// What sort of vehicle something is. Buses carry passengers; trucks carry
/// one cargo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind {
    #[default]
    Bus,
    Truck,
    /// A locomotive and its cars, on rail (`Vehicle::train`).
    Train,
    /// A streetcar: one car on tram track in a road (`Vehicle::train`), calling
    /// at ordinary road stops.
    Tram,
}

/// The fixed facts about a kind of vehicle. Prices here are base values; read
/// what a company actually pays through `Sim::price`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleSpec {
    /// "BUS": names vehicles ("BUS 3") and labels the UI.
    pub name: &'static str,
    /// "BUSES".
    pub plural: &'static str,
    /// Buying one.
    pub price: Money,
    /// Yearly running cost, charged daily.
    pub running: Money,
    /// Passengers or tonnes it holds.
    pub capacity: u32,
    /// Real top speed in km/h; see `tiles_per_tick`.
    pub speed_kmh: f32,
    /// Ticks it stands at a stop to unload and load.
    pub dwell: u32,
    /// The kind of stop it calls at.
    pub stop: StationKind,
}

impl VehicleSpec {
    /// Tiles it drives per tick (one game hour) on a grid of `scale`: its real
    /// speed slowed by `TIME_SCALE`.
    pub fn tiles_per_tick(&self, scale: Scale) -> f32 {
        scale.tiles(self.speed_kmh * 1000.0 / TIME_SCALE)
    }

    /// `tiles_per_tick` for a model running at `pct` of this speed.
    pub fn tiles_per_tick_at(&self, scale: Scale, pct: i64) -> f32 {
        self.tiles_per_tick(scale) * pct as f32 / 100.0
    }
}

const BUS: VehicleSpec = VehicleSpec {
    name: "BUS",
    plural: "BUSES",
    price: BUS_PRICE,
    running: BUS_RUNNING,
    capacity: BUS_CAPACITY,
    speed_kmh: BUS_SPEED_KMH,
    dwell: BUS_DWELL,
    stop: StationKind::Bus,
};

const TRUCK: VehicleSpec = VehicleSpec {
    name: "TRUCK",
    plural: "TRUCKS",
    price: TRUCK_PRICE,
    running: TRUCK_RUNNING,
    capacity: TRUCK_CAPACITY,
    speed_kmh: BUS_SPEED_KMH,
    dwell: BUS_DWELL,
    stop: StationKind::Truck,
};

/// A train's spec: the locomotive. Its `capacity` is that of one coach;
/// cars are bought one by one (`Command::BuyTrain`) and a train's own
/// capacity is `Train::capacity`.
const TRAIN: VehicleSpec = VehicleSpec {
    name: "TRAIN",
    plural: "TRAINS",
    price: LOCO_PRICE,
    running: LOCO_RUNNING,
    capacity: COACH_CAPACITY,
    speed_kmh: LOCO_SPEED_KMH,
    dwell: TRAIN_DWELL,
    stop: StationKind::Rail,
};

/// A tram's spec. Its capacity is that of its one car. It calls at the same
/// stops as a bus (`StationKind::Bus`) that stand on tram track.
const TRAM: VehicleSpec = VehicleSpec {
    name: "TRAM",
    plural: "TRAMS",
    price: TRAM_PRICE,
    running: TRAM_RUNNING,
    capacity: TRAM_CAPACITY,
    speed_kmh: TRAM_SPEED_KMH,
    dwell: TRAM_DWELL,
    stop: StationKind::Bus,
};

/// One make of a kind of vehicle: percentages of the kind's base `VehicleSpec`,
/// and how often it breaks down. Model 0 of every kind is the standard one
/// (all 100). Trains and trams ignore `capacity_pct` (their cars set it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleModel {
    pub name: &'static str,
    pub price_pct: i64,
    pub running_pct: i64,
    pub capacity_pct: i64,
    pub speed_pct: i64,
    /// 0 to 100: a model at 100 never breaks down.
    pub reliability: u32,
}

const fn model(
    name: &'static str,
    price_pct: i64,
    running_pct: i64,
    capacity_pct: i64,
    speed_pct: i64,
    reliability: u32,
) -> VehicleModel {
    VehicleModel {
        name,
        price_pct,
        running_pct,
        capacity_pct,
        speed_pct,
        reliability,
    }
}

const BUS_MODELS: [VehicleModel; 5] = [
    model("STANDARD", 100, 100, 100, 100, 85),
    model("MINIBUS", 65, 75, 60, 105, 75),
    model("ARTICULATED", 150, 135, 170, 85, 75),
    model("EXPRESS COACH", 140, 125, 85, 135, 85),
    model("HEAVY DUTY", 125, 95, 100, 85, 97),
];
const TRUCK_MODELS: [VehicleModel; 5] = [
    model("STANDARD", 100, 100, 100, 100, 85),
    model("LIGHT TRUCK", 65, 75, 60, 105, 75),
    model("HEAVY HAULER", 155, 135, 175, 80, 75),
    model("FAST FREIGHTER", 140, 125, 85, 135, 85),
    model("WORKHORSE", 125, 95, 100, 85, 97),
];
const TRAIN_MODELS: [VehicleModel; 4] = [
    model("STANDARD", 100, 100, 100, 100, 85),
    model("SWITCHER", 60, 80, 100, 70, 80),
    model("EXPRESS DIESEL", 160, 130, 100, 130, 80),
    model("WORKHORSE", 130, 95, 100, 90, 97),
];
const TRAM_MODELS: [VehicleModel; 4] = [
    model("STANDARD", 100, 100, 100, 100, 85),
    model("BUDGET CAR", 65, 80, 100, 85, 75),
    model("EXPRESS CAR", 150, 130, 100, 130, 80),
    model("SERVICE CAR", 125, 95, 100, 90, 97),
];

/// Chance per driving tick of a breakdown, per point of unreliability.
const BREAKDOWN_PER_POINT: f32 = 0.0001;
/// A breakdown lasts this many ticks, at random.
const BREAKDOWN_TICKS: std::ops::Range<u32> = 8..24;

impl VehicleKind {
    /// The makes of this kind a company can buy.
    pub fn models(self) -> &'static [VehicleModel] {
        match self {
            VehicleKind::Bus => &BUS_MODELS,
            VehicleKind::Truck => &TRUCK_MODELS,
            VehicleKind::Train => &TRAIN_MODELS,
            VehicleKind::Tram => &TRAM_MODELS,
        }
    }

    /// Model `i` (the standard one if out of range).
    pub fn model(self, i: u8) -> &'static VehicleModel {
        let all = self.models();
        &all[(i as usize).min(all.len() - 1)]
    }

    pub const ALL: [VehicleKind; 4] = [
        VehicleKind::Bus,
        VehicleKind::Truck,
        VehicleKind::Train,
        VehicleKind::Tram,
    ];

    pub fn spec(self) -> &'static VehicleSpec {
        match self {
            VehicleKind::Bus => &BUS,
            VehicleKind::Truck => &TRUCK,
            VehicleKind::Train => &TRAIN,
            VehicleKind::Tram => &TRAM,
        }
    }
}

/// What a vehicle carries: passengers, or tonnes of one cargo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Carries {
    Passengers,
    Cargo(Cargo),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum State {
    /// On the way to `route[next]`.
    Driving,
    /// Standing at `route[next]` for this many more ticks.
    Loading(u32),
    /// No road leads to the next stop; tries again at this tick.
    Lost(u64),
    /// Standing at `route[next]` after its dwell, under a "load until full"
    /// order: loads as things arrive, and leaves once full or once nothing
    /// more can come (`Sim::can_fill`).
    Waiting,
}

/// Passengers on board who got on at the same stop on the same day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Load {
    pub from: StationId,
    pub count: u32,
    pub day: u64,
}

impl Load {
    /// `count` more who got on at `from` today: joins that day's load there,
    /// or starts one.
    pub fn stack(loads: &mut Vec<Load>, from: StationId, count: u32, day: u64) {
        match loads.iter_mut().find(|l| l.from == from && l.day == day) {
            Some(l) => l.count += count,
            None => loads.push(Load { from, count, day }),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: VehicleId,
    pub owner: CompanyId,
    /// "BUS 3": numbered per company.
    pub name: String,
    /// What sort of vehicle it is. Older saves lack it; `Sim::after_load`
    /// derives it from `freight`.
    #[serde(default)]
    pub kind: VehicleKind,
    /// The route it is on.
    #[serde(default)]
    pub line: super::routes::RouteId,
    /// Its route's stops, visited in order, then round again (kept in step with
    /// the route).
    pub route: Vec<StationId>,
    /// Index into `route` of the stop it is heading to or standing at.
    pub next: usize,
    pub state: State,
    /// Position on the ground (x, z), and where it was a tick ago (to smooth drawing).
    pub pos: [f32; 2],
    pub prev: [f32; 2],
    /// Direction of travel in radians (atan2 of z, x), now and a tick ago.
    pub heading: f32,
    pub prev_heading: f32,
    /// Points still to drive through, nearest first; their tiles in `path`.
    pub waypoints: Vec<[f32; 2]>,
    pub path: Vec<Tile>,
    pub cargo: Vec<Load>,
    pub capacity: u32,
    /// Which make it is (`VehicleKind::model`). Older saves have the standard.
    #[serde(default)]
    pub model: u8,
    /// Ticks left of a breakdown, standing still.
    #[serde(default)]
    pub breakdown: u32,
    /// The cargo it carries, if any (buses carry passengers). The saved form
    /// of `carries()`.
    #[serde(default)]
    pub freight: Option<super::industry::Cargo>,
    pub profit_this_year: Money,
    pub profit_last_year: Money,
    pub bought_day: u64,
    /// A train's consist and where it is on the track; `None` for road
    /// vehicles. Older saves have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub train: Option<Box<Train>>,
}

impl Vehicle {
    /// What sort of vehicle it is.
    pub fn kind(&self) -> VehicleKind {
        self.kind
    }

    /// Its make.
    pub fn make(&self) -> &'static VehicleModel {
        self.kind.model(self.model)
    }

    /// Passengers, or the one cargo it is set to carry.
    pub fn carries(&self) -> Carries {
        match self.freight {
            Some(c) => Carries::Cargo(c),
            None => Carries::Passengers,
        }
    }

    /// Passengers, or tonnes, on board (a train: all its cars).
    pub fn passengers(&self) -> u32 {
        match &self.train {
            Some(t) => t.carried(),
            None => self.cargo.iter().map(|l| l.count).sum(),
        }
    }

    pub fn target(&self) -> StationId {
        self.route[self.next % self.route.len()]
    }
}

/// The road network as a search graph: every road tile, joined to the road
/// tiles it links to, one step each.
pub struct RoadGraph<'a>(pub &'a super::roads::Roads);

impl super::path::Graph for RoadGraph<'_> {
    type Node = Tile;

    fn edges(&self, t: Tile, out: &mut Vec<(Tile, u32)>) {
        out.extend(self.0.neighbours(t).map(|n| (n, 1)));
    }

    fn estimate(&self, t: Tile, goal: Tile) -> u32 {
        t.0.abs_diff(goal.0) + t.1.abs_diff(goal.1)
    }
}

/// Shortest road path between two tiles (both ends included), over everyone's roads.
pub fn find_path(sim: &Sim, from: Tile, to: Tile) -> Option<Vec<Tile>> {
    if !sim.roads.has(from) || !sim.roads.has(to) {
        return None;
    }
    let cap = super::path::cap_for(sim.size, 400_000);
    super::path::astar(&RoadGraph(&sim.roads), from, to, cap)
}

/// The points a bus drives through along `path`: each tile's centre, moved
/// `offset` tiles into the right-hand lane (mitred at corners so turns are
/// smooth).
pub fn lane_points(path: &[Tile], offset: f32) -> Vec<[f32; 2]> {
    let dir = |a: Tile, b: Tile| [b.0 as f32 - a.0 as f32, b.1 as f32 - a.1 as f32];
    let right = |d: [f32; 2]| [-d[1], d[0]];
    let n = path.len();
    (0..n)
        .map(|i| {
            let c = [path[i].0 as f32 + 0.5, path[i].1 as f32 + 0.5];
            if n < 2 {
                return c;
            }
            let din = if i > 0 {
                dir(path[i - 1], path[i])
            } else {
                dir(path[0], path[1])
            };
            let dout = if i + 1 < n {
                dir(path[i], path[i + 1])
            } else {
                din
            };
            let (a, b) = (right(din), right(dout));
            let dot = a[0] * b[0] + a[1] * b[1];
            let off = if dot < -0.5 {
                b // a U-turn: take the new lane
            } else {
                let k = 1.0 / (1.0 + dot);
                [(a[0] + b[0]) * k, (a[1] + b[1]) * k]
            };
            [c[0] + off[0] * offset, c[1] + off[1] * offset]
        })
        .collect()
}

impl Sim {
    pub fn vehicle(&self, id: VehicleId) -> Option<&Vehicle> {
        self.vehicles.iter().find(|v| v.id == id)
    }

    /// The tile a vehicle is on.
    pub fn vehicle_tile(&self, v: &Vehicle) -> Tile {
        let max = self.size as f32 - 1.0;
        (
            v.pos[0].clamp(0.0, max) as u32,
            v.pos[1].clamp(0.0, max) as u32,
        )
    }

    /// Checks a route: at least two stops, all the company's, each reachable
    /// from the one before (and the first from the last).
    pub fn check_route(&self, company: CompanyId, route: &[StationId]) -> Result<(), String> {
        if route.len() < 2 {
            return Err("A ROUTE NEEDS TWO STOPS".into());
        }
        let mut tiles = Vec::with_capacity(route.len());
        for &id in route {
            let s = self.station(id).ok_or("NO SUCH STOP")?;
            if s.owner != company {
                return Err(format!("{} IS NOT YOUR STOP", s.name));
            }
            tiles.push((s.tile, s.name.clone()));
        }
        let rail = self.stops_kind(route) == Some(StationKind::Rail);
        let kinds: Vec<_> = route
            .iter()
            .filter_map(|&id| self.station(id).map(|s| s.kind))
            .collect();
        if kinds.iter().any(|&k| k != kinds[0]) {
            return Err("BUS STOPS AND TRUCK STOPS CANNOT SHARE A ROUTE".into());
        }
        for i in 0..tiles.len() {
            let (a, b) = (&tiles[i], &tiles[(i + 1) % tiles.len()]);
            if a.0 == b.0 {
                return Err("THE SAME STOP TWICE IN A ROW".into());
            }
            if rail {
                let (ia, ib) = (route[i], route[(i + 1) % route.len()]);
                if !self.rail_connected(ia, ib) {
                    return Err(format!("NO TRACK FROM {} TO {}", a.1, b.1));
                }
            } else if find_path(self, a.0, b.0).is_none() {
                return Err(format!("NO ROAD FROM {} TO {}", a.1, b.1));
            }
        }
        Ok(())
    }

    /// A new vehicle of `kind` on route `line` (carrying `freight`, if any),
    /// standing at its first stop, about to load.
    pub(super) fn spawn_vehicle(
        &mut self,
        owner: CompanyId,
        line: super::routes::RouteId,
        kind: VehicleKind,
        freight: Option<Cargo>,
    ) -> VehicleId {
        let spec = kind.spec();
        let model = self.company(owner).model(kind);
        let make = kind.model(model);
        let route = self.route(line).expect("checked").stops.clone();
        let (id, number) = self.next_vehicle(owner, kind);
        let tile = self.station(route[0]).expect("checked").tile;
        let p = [tile.0 as f32 + 0.5, tile.1 as f32 + 0.5];
        self.vehicles.push(Vehicle {
            id,
            owner,
            name: format!("{} {number}", spec.name),
            kind,
            line,
            route,
            next: 0,
            state: State::Loading(spec.dwell),
            pos: p,
            prev: p,
            heading: 0.0,
            prev_heading: 0.0,
            waypoints: Vec::new(),
            path: Vec::new(),
            cargo: Vec::new(),
            capacity: (spec.capacity as i64 * make.capacity_pct / 100).max(1) as u32,
            model,
            breakdown: 0,
            freight,
            profit_this_year: 0,
            profit_last_year: 0,
            bought_day: self.day(),
            train: None,
        });
        // Loading starts with the arrival bookkeeping (it is "at" its first stop).
        let i = self.vehicles.len() - 1;
        self.call_at(i);
        id
    }

    /// What a new vehicle of `kind` on a route costs (carrying `freight`, if
    /// any), or why it can't run there.
    pub(super) fn quote_buy(
        &self,
        company: CompanyId,
        kind: VehicleKind,
        route: &RouteSpec,
        freight: Option<Cargo>,
    ) -> Result<Money, Refusal> {
        let spec = kind.spec();
        let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
        self.check_route(company, &stops).map_err(Refusal::new)?;
        if self.stops_kind(&stops) != Some(spec.stop) {
            return Err(Refusal::new(format!(
                "{} NEED {}",
                spec.plural,
                spec.stop.plural()
            )));
        }
        if let Some(c) = freight
            && !self.route_cargoes(&stops).contains(&c)
        {
            return Err(Refusal::new(format!(
                "NO STOP ON THIS ROUTE BOTH GETS AND TAKES {}",
                c.name()
            )));
        }
        Ok(self.model_price(kind, self.company(company).model(kind)))
    }

    /// What a new vehicle of `kind` and make `model` costs today.
    pub fn model_price(&self, kind: VehicleKind, model: u8) -> Money {
        self.price(Price::Vehicle(kind)) * kind.model(model).price_pct / 100
    }

    /// Its yearly running cost today.
    pub fn model_running(&self, kind: VehicleKind, model: u8) -> Money {
        self.price(Price::Running(kind)) * kind.model(model).running_pct / 100
    }

    /// `Command::ChooseModel`: free; the company's next purchases of `kind`
    /// are this make.
    pub(super) fn quote_choose_model(
        &self,
        kind: VehicleKind,
        model: u8,
    ) -> Result<Money, Refusal> {
        if model as usize >= kind.models().len() {
            return Err(Refusal::new("NO SUCH MODEL"));
        }
        Ok(0)
    }

    pub(super) fn apply_choose_model(&mut self, company: CompanyId, kind: VehicleKind, model: u8) {
        self.company_mut(company).models[kind as usize] = model;
    }

    /// Rolls a breakdown for a moving vehicle (or counts one down); true
    /// while it stands broken.
    pub(super) fn broken_down(&mut self, i: usize, moving: bool) -> bool {
        let v = &mut self.vehicles[i];
        if v.breakdown > 0 {
            v.breakdown -= 1;
            return true;
        }
        if !moving {
            return false;
        }
        let p = (100 - v.make().reliability) as f32 * BREAKDOWN_PER_POINT;
        if p > 0.0 && self.rng.chance(p) {
            let n = self
                .rng
                .range(BREAKDOWN_TICKS.start as f32, BREAKDOWN_TICKS.end as f32);
            self.vehicles[i].breakdown = n as u32;
            return true;
        }
        false
    }

    /// Buys a vehicle on `route` with `spawn`; the first on a route makes
    /// the news ("<company> OPENS <what> ROUTE").
    pub(super) fn buy_on_route(
        &mut self,
        company: CompanyId,
        route: &RouteSpec,
        what: &str,
        spawn: impl FnOnce(&mut Self, super::routes::RouteId),
    ) {
        let line = self.resolve_route(company, route);
        let opens = self.vehicles_on(line).next().is_none();
        spawn(self, line);
        if opens {
            let stops = self.route(line).expect("resolved").stops.clone();
            let tile = self.station(stops[0]).map(|s| s.tile);
            let text = format!(
                "{} OPENS {what} ROUTE: {}",
                self.company(company).name,
                self.route_summary(&stops)
            );
            self.post(super::news::NewsKind::Company, text, Some(company), tile);
        }
    }

    /// The id and per-company number for a new vehicle of `kind`.
    pub(super) fn next_vehicle(
        &mut self,
        owner: CompanyId,
        kind: VehicleKind,
    ) -> (VehicleId, usize) {
        let id = self.next_vehicle_id;
        self.next_vehicle_id += 1;
        let number = self
            .vehicles
            .iter()
            .filter(|v| v.owner == owner && v.kind == kind)
            .count()
            + 1;
        (id, number)
    }

    /// Buys the vehicle `quote_buy` priced; the first on a route makes the news.
    pub(super) fn apply_buy(
        &mut self,
        company: CompanyId,
        kind: VehicleKind,
        route: &RouteSpec,
        freight: Option<Cargo>,
    ) {
        let what = match freight {
            Some(c) => format!("A {}", c.name()),
            None => format!("A {}", kind.spec().name),
        };
        self.buy_on_route(company, route, &what, |s, line| {
            s.spawn_vehicle(company, line, kind, freight);
        });
    }

    /// `Command::SellBus`: part of the price back (a negative cost).
    pub(super) fn quote_sell(&self, company: CompanyId, id: VehicleId) -> Result<Money, Refusal> {
        match self.vehicle(id) {
            Some(v) if v.owner == company => Ok(-self.resale(v)),
            Some(_) => Err(Refusal::new("NOT YOUR BUS")),
            None => Err(Refusal::new("NO SUCH BUS")),
        }
    }

    pub(super) fn apply_sell(&mut self, id: VehicleId) {
        self.release_train(id);
        self.vehicles.retain(|v| v.id != id);
    }

    /// `Command::SetRoute`: free, if the vehicle can drive the route.
    pub(super) fn quote_set_route(
        &self,
        company: CompanyId,
        id: VehicleId,
        route: &RouteSpec,
    ) -> Result<Money, Refusal> {
        match self.vehicle(id) {
            Some(v) if v.owner == company => {
                let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
                self.check_route(company, &stops).map_err(Refusal::new)?;
                self.fits_vehicles(&stops, [v]).map_err(Refusal::new)?;
                Ok(0)
            }
            Some(_) => Err(Refusal::new("NOT YOUR BUS")),
            None => Err(Refusal::new("NO SUCH BUS")),
        }
    }

    pub(super) fn apply_set_route(&mut self, company: CompanyId, id: VehicleId, route: &RouteSpec) {
        let line = self.resolve_route(company, route);
        let stops = self.route(line).expect("resolved").stops.clone();
        if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == id) {
            v.line = line;
            v.route = stops;
            v.next = 0;
            v.state = State::Lost(0); // re-plan next tick
        }
    }

    /// Older saves: vehicles had no kind, only `freight`.
    pub(super) fn adopt_kinds(&mut self) {
        for v in &mut self.vehicles {
            if v.kind == VehicleKind::Bus && v.freight.is_some() {
                v.kind = VehicleKind::Truck;
            }
        }
    }

    pub fn vehicles_calling_at(&self, id: StationId) -> usize {
        self.vehicles
            .iter()
            .filter(|v| v.route.contains(&id))
            .count()
    }

    /// One tick for every vehicle.
    pub(super) fn vehicles_tick(&mut self, world: &World) {
        let mut wrecked = Vec::new();
        for i in 0..self.vehicles.len() {
            let v = &mut self.vehicles[i];
            v.prev = v.pos;
            v.prev_heading = v.heading;
            if v.train.is_some() {
                if !self.train_tick(i, world) {
                    wrecked.push(self.vehicles[i].id);
                }
                continue;
            }
            let moving = self.vehicles[i].state == State::Driving;
            if self.broken_down(i, moving) {
                continue;
            }
            if moving {
                self.drive(i);
            } else {
                self.dwell_step(i);
            }
        }
        if !wrecked.is_empty() {
            self.wreck_trains(&wrecked);
        }
    }

    /// One tick of what a vehicle does when it is not moving: count down its
    /// dwell, wait to fill, or set off again when it was lost and the retry
    /// is due. Shared by road vehicles and trains.
    pub(super) fn dwell_step(&mut self, i: usize) {
        match self.vehicles[i].state {
            State::Loading(0) => {
                if self.wants_more(i) {
                    self.vehicles[i].state = State::Waiting;
                } else {
                    self.leave(i);
                }
            }
            State::Loading(n) => self.vehicles[i].state = State::Loading(n - 1),
            State::Waiting => self.wait(i),
            State::Lost(at) if self.tick >= at => self.depart(i),
            State::Lost(_) | State::Driving => {}
        }
    }

    /// Done at this stop: on to the next.
    pub(super) fn leave(&mut self, i: usize) {
        let v = &mut self.vehicles[i];
        v.next = (v.next + 1) % v.route.len();
        self.depart(i);
    }

    /// Whether a vehicle at the end of its dwell should stay and wait: its
    /// stop's orders say to load until full, it has room, and more can come.
    pub(super) fn wants_more(&self, i: usize) -> bool {
        let v = &self.vehicles[i];
        if v.train.is_some() {
            return self.stop_order(v).wait_full && self.train_can_fill(v);
        }
        self.stop_order(v).wait_full && v.passengers() < v.capacity && self.can_fill(v)
    }

    /// A tick waiting to fill: board what has arrived, then leave if full, if
    /// the order was taken off, or (checked once a day) if nothing more can come.
    pub(super) fn wait(&mut self, i: usize) {
        let (sid, what) = {
            let v = &self.vehicles[i];
            (v.target(), v.carries())
        };
        let daily = self.tick.is_multiple_of(super::TICKS_PER_DAY);
        if self.vehicles[i].train.is_some() {
            self.train_board(i);
            let v = &self.vehicles[i];
            let full = !v.train.as_ref().is_some_and(|t| t.has_room());
            if full || !self.stop_order(v).wait_full || (daily && !self.train_can_fill(v)) {
                self.leave(i);
            }
            return;
        }
        self.board(i, sid, what);
        let v = &self.vehicles[i];
        let full = v.passengers() >= v.capacity;
        if full || !self.stop_order(v).wait_full || (daily && !self.can_fill(v)) {
            self.leave(i);
        }
    }

    /// Whether more of what a vehicle carries can still come to the stop it
    /// is at, for it to load: the stop is its owner's and gathers that, and
    /// something within reach makes it. Passengers: a house with people in
    /// the stop's catchment. Cargo: an industry in reach that makes it, which
    /// for a smelter or factory means it has stock to work or made something
    /// this month or last. Depends only on saved state, so it is deterministic.
    pub fn can_fill(&self, v: &Vehicle) -> bool {
        self.can_fill_what(v.owner, v.target(), v.carries())
    }

    /// `can_fill` for a company's vehicle carrying `what` at stop `sid`.
    pub(super) fn can_fill_what(&self, owner: CompanyId, sid: StationId, what: Carries) -> bool {
        let Some(st) = self.station(sid) else {
            return false;
        };
        if st.owner != owner {
            return false;
        }
        match what {
            Carries::Passengers => {
                st.kind.gathers_passengers()
                    && self
                        .houses
                        .iter()
                        .any(|h| h.population > 0 && self.station_covers(st, h.tile))
            }
            Carries::Cargo(c) => {
                st.kind.gathers_cargo()
                    && self.industries.iter().any(|ind| {
                        ind.kind.produces() == Some(c)
                            && (ind.kind.accepts().is_empty()
                                || ind.stock > 0
                                || ind.produced_month > 0
                                || ind.produced_last_month > 0)
                            && self.station_reaches(st, ind)
                    })
            }
        }
    }

    /// Plans the way to the next stop and sets off (or gets lost).
    pub(super) fn depart(&mut self, i: usize) {
        if self.vehicles[i].train.is_some() {
            return self.train_depart(i);
        }
        let v = &self.vehicles[i];
        let from = self.vehicle_tile(v);
        let target = self.station(v.target()).map(|s| s.tile);
        let path = target.and_then(|to| find_path(self, from, to));
        let v = &mut self.vehicles[i];
        match path {
            Some(path) => {
                v.waypoints = lane_points(&path, self.scale.tiles(LANE_OFFSET_M));
                v.path = path;
                v.state = State::Driving;
            }
            None => {
                v.waypoints.clear();
                v.path.clear();
                v.state = State::Lost(self.tick + super::TICKS_PER_DAY);
            }
        }
    }

    fn drive(&mut self, i: usize) {
        let v = &self.vehicles[i];
        let mut budget = v
            .kind()
            .spec()
            .tiles_per_tick_at(self.scale, v.make().speed_pct);
        loop {
            let v = &self.vehicles[i];
            let Some(&wp) = v.waypoints.first() else {
                self.call_at(i);
                return;
            };
            // The road ahead was dug up: find another way.
            if let Some(&t) = v.path.first()
                && !self.roads.has(t)
            {
                self.depart(i);
                return;
            }
            let v = &mut self.vehicles[i];
            let d = [wp[0] - v.pos[0], wp[1] - v.pos[1]];
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if len > 1e-4 {
                v.heading = d[1].atan2(d[0]);
            }
            if len > budget {
                v.pos = [
                    v.pos[0] + d[0] / len * budget,
                    v.pos[1] + d[1] / len * budget,
                ];
                return;
            }
            v.pos = wp;
            budget -= len;
            v.waypoints.remove(0);
            v.path.remove(0);
        }
    }

    /// A vehicle at a stop, whatever it carries: what it brought from
    /// elsewhere is delivered and paid for if the stop takes it, then it loads
    /// what is waiting for it and stands for its dwell time.
    pub(super) fn call_at(&mut self, i: usize) {
        if self.vehicles[i].train.is_some() {
            return self.train_call_at(i);
        }
        let today = self.day();
        let (owner, sid, what, spec) = {
            let v = &self.vehicles[i];
            (v.owner, v.target(), v.carries(), v.kind.spec())
        };
        let Some(st) = self.station(sid) else {
            // The stop is gone: skip it.
            let v = &mut self.vehicles[i];
            v.next = (v.next + 1) % v.route.len();
            v.state = State::Loading(0);
            return;
        };
        let (here, accepts) = (st.tile, self.station_accepts(st, what));
        let mut income: Money = 0;
        let mut delivered = 0;
        if accepts {
            let metres: HashMap<StationId, u32> = self
                .stations
                .iter()
                .map(|s| (s.id, self.distance_m(s.tile, here)))
                .collect();
            let mut cargo = std::mem::take(&mut self.vehicles[i].cargo);
            cargo.retain(|l| {
                if l.from == sid {
                    return true;
                }
                let dist = metres.get(&l.from).copied().unwrap_or(0);
                income += self.delivery_pay(what, dist, today - l.day) * l.count as Money;
                delivered += l.count;
                false
            });
            let v = &mut self.vehicles[i];
            v.cargo = cargo;
            v.profit_this_year += income;
        }
        if delivered > 0
            && let Carries::Cargo(c) = what
        {
            self.deliver(here, c, delivered);
        }
        let st = self.station_mut(sid).expect("exists");
        st.delivered_month += delivered;
        let first_visit = st.owner == owner && st.last_pickup.is_none();
        let town = st.town;
        self.board(i, sid, what);
        if what == Carries::Passengers
            && let Some(t) = town
        {
            // The company's first bus into this town makes the news.
            let before = self.stations.iter().any(|o| {
                o.owner == owner && o.town == Some(t) && o.id != sid && o.last_pickup.is_some()
            });
            if first_visit && !before {
                let text = format!(
                    "FIRST {} {} ARRIVES IN {}",
                    self.company(owner).name,
                    spec.name,
                    self.towns[t as usize].name
                );
                self.post(super::news::NewsKind::Town, text, Some(owner), Some(here));
            }
        }
        self.vehicles[i].state = State::Loading(spec.dwell);
        if income > 0 {
            self.company_mut(owner).book(Category::Income, income);
            self.events.push(super::Event::Income {
                company: owner,
                tile: here,
                amount: income,
            });
        }
    }

    /// Vehicle `i` loads what is waiting for it at its own stop `sid`, as
    /// much as it has room for; the stop and town count who boarded.
    fn board(&mut self, i: usize, sid: StationId, what: Carries) -> u32 {
        let today = self.day();
        let (owner, room) = {
            let v = &self.vehicles[i];
            (v.owner, v.capacity.saturating_sub(v.passengers()))
        };
        let loaded = self.station_load(sid, owner, what, room);
        if loaded > 0 {
            Load::stack(&mut self.vehicles[i].cargo, sid, loaded, today);
        }
        loaded
    }

    /// Daily running costs.
    pub(super) fn vehicles_day(&mut self) {
        for i in 0..self.vehicles.len() {
            let owner = self.vehicles[i].owner;
            let daily = self.running_cost(&self.vehicles[i]) / 365;
            self.vehicles[i].profit_this_year -= daily;
            self.company_mut(owner).book(Category::Running, -daily);
        }
    }

    pub(super) fn vehicles_year(&mut self) {
        for v in &mut self.vehicles {
            v.profit_last_year = std::mem::take(&mut v.profit_this_year);
        }
    }

    /// Where a vehicle is drawn `alpha` of the way from its last tick to now.
    pub fn vehicle_pose(v: &Vehicle, alpha: f32) -> ([f32; 2], f32) {
        let p = [
            v.prev[0] + (v.pos[0] - v.prev[0]) * alpha,
            v.prev[1] + (v.pos[1] - v.prev[1]) * alpha,
        ];
        let mut d = v.heading - v.prev_heading;
        while d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        }
        while d < -std::f32::consts::PI {
            d += std::f32::consts::TAU;
        }
        (p, v.prev_heading + d * alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::roads::l_path;
    use crate::sim::routes::RouteSpec;
    use crate::world::World;

    /// A flat world with a straight road between two stops far apart, away from towns.
    fn line() -> (World, Sim, StationId, StationId) {
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 1);
        // Clear the towns so the test controls everything (one is kept to own
        // the houses added below).
        s.towns.truncate(1);
        s.houses.clear();
        s.roads = crate::sim::roads::Roads::new(w.size);
        s.after_load();
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((10, 10), (40, 10)),
            },
        )
        .unwrap();
        s.apply(&w, PLAYER, &Command::BuildStation { tile: (12, 10) })
            .unwrap();
        s.apply(&w, PLAYER, &Command::BuildStation { tile: (38, 10) })
            .unwrap();
        // People near both ends, so passengers are accepted there.
        for t in [(12, 11), (38, 11)] {
            s.add_house(crate::sim::towns::House {
                tile: t,
                town: 0,
                population: 40,
                style: 0,
                ..Default::default()
            });
        }
        let (a, b) = (s.stations[0].id, s.stations[1].id);
        (w, s, a, b)
    }

    fn buy_bus(s: &mut Sim, w: &World, a: StationId, b: StationId) -> Result<Money, Refusal> {
        s.apply(
            w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
    }

    #[test]
    fn models_trade_price_capacity_and_speed() {
        let (w, mut s, a, b) = line();
        let kind = VehicleKind::Bus;
        assert!(
            s.apply(&w, PLAYER, &Command::ChooseModel { kind, model: 99 })
                .is_err()
        );
        let base = s.price(Price::Vehicle(kind));
        s.apply(&w, PLAYER, &Command::ChooseModel { kind, model: 2 })
            .unwrap();
        let cost = buy_bus(&mut s, &w, a, b).unwrap();
        let m = kind.model(2);
        assert_eq!(cost, base * m.price_pct / 100);
        let v = &s.vehicles[0];
        assert_eq!(v.model, 2);
        assert_eq!(
            v.capacity as i64,
            kind.spec().capacity as i64 * m.capacity_pct / 100
        );
        assert!(v.capacity > kind.spec().capacity);
        assert!(s.running_cost(v) > s.price(Price::Running(kind)));
        // Selling returns a share of the model's price, not the base's.
        assert!(s.resale(v) > base * BUS_RESALE_PCT / 100);
    }

    #[test]
    fn unreliable_models_break_down_more() {
        let breakdowns = |model: u8| {
            let (w, mut s, a, b) = line();
            s.apply(
                &w,
                PLAYER,
                &Command::ChooseModel {
                    kind: VehicleKind::Bus,
                    model,
                },
            )
            .unwrap();
            buy_bus(&mut s, &w, a, b).unwrap();
            let mut count = 0;
            let mut was = false;
            for _ in 0..20_000 {
                s.vehicles[0].state = State::Driving;
                s.vehicles[0].waypoints = vec![[30.0, 10.5]];
                s.vehicles[0].path = vec![(30, 10)];
                s.vehicles[0].pos = [12.0, 10.5];
                s.vehicles_tick(&w);
                let now = s.vehicles[0].breakdown > 0;
                count += (now && !was) as u32;
                was = now;
            }
            count
        };
        // The minibus (75) against the heavy duty bus (97).
        assert!(breakdowns(1) > breakdowns(4) * 3);
        assert!(breakdowns(1) > 0);
    }

    #[test]
    fn a_broken_down_vehicle_stands_still() {
        let (w, mut s, a, b) = line();
        buy_bus(&mut s, &w, a, b).unwrap();
        s.vehicles[0].state = State::Driving;
        s.vehicles[0].waypoints = vec![[30.0, 10.5]];
        s.vehicles[0].path = vec![(30, 10)];
        s.vehicles[0].pos = [12.0, 10.5];
        s.vehicles[0].breakdown = 5;
        for _ in 0..5 {
            s.vehicles_tick(&w);
            assert_eq!(s.vehicles[0].pos, [12.0, 10.5]);
        }
        assert_eq!(s.vehicles[0].breakdown, 0);
    }

    #[test]
    fn paths_follow_roads() {
        let (_, s, ..) = line();
        let p = find_path(&s, (10, 10), (40, 10)).unwrap();
        assert_eq!(p.len(), 31);
        assert!(find_path(&s, (10, 10), (10, 11)).is_none(), "no road there");
    }

    #[test]
    fn lanes_keep_right_and_turn_smoothly() {
        let pts = lane_points(&l_path((0, 0), (2, 2)), 0.14);
        // Heading east along z = 0.5: the right-hand lane is south (+z).
        assert!(pts[0][1] > 0.5);
        // The corner point sits inside the turn.
        assert!(pts[2][0] < 2.5 && pts[2][1] > 0.5);
    }

    #[test]
    fn a_bus_carries_passengers_and_earns_fares() {
        let (w, mut s, a, b) = line();
        s.station_mut(a).unwrap().waiting = 20;
        let cost = s
            .apply(
                &w,
                PLAYER,
                &Command::BuyBus {
                    route: RouteSpec::Stops(vec![a, b]),
                },
            )
            .unwrap();
        assert_eq!(cost, BUS_PRICE);
        assert_eq!(
            s.vehicles[0].passengers(),
            20,
            "boards at once at its first stop"
        );
        assert_eq!(s.station(a).unwrap().waiting, 0);
        let before = s.company(PLAYER).money;
        // 26 tiles at the bus's speed on this grid, and a day to spare (but
        // not so long that it is back at the first stop).
        let speed = VehicleKind::Bus.spec().tiles_per_tick(s.scale);
        for _ in 0..(26.0 / speed) as u32 + 24 {
            s.step(&w);
        }
        let v = &s.vehicles[0];
        assert!(v.pos[0] > 30.0 || v.next == 0, "moved: {:?}", v.pos);
        let paid = s.company(PLAYER).ledger.this_year[Category::Income as usize];
        assert!(paid > 0, "fares were paid");
        assert!(s.company(PLAYER).money > before - 1000);
        assert_eq!(s.station(b).unwrap().delivered_month, 20);
    }

    #[test]
    fn routes_must_be_reachable_and_own() {
        let (w, mut s, a, _) = line();
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((10, 20), (14, 20)),
            },
        )
        .unwrap();
        s.apply(&w, PLAYER, &Command::BuildStation { tile: (12, 20) })
            .unwrap();
        let island = s.stations[2].id;
        let r = s.quote(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, island]),
            },
        );
        assert!(r.unwrap_err().reason.starts_with("NO ROAD FROM"));
        let r = s.quote(
            &w,
            1,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, island]),
            },
        );
        assert!(r.unwrap_err().reason.contains("NOT YOUR STOP"));
    }

    #[test]
    fn digging_up_the_road_strands_the_bus_until_rebuilt() {
        let (w, mut s, a, b) = line();
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
        .unwrap();
        s.apply(
            &w,
            PLAYER,
            &Command::RemoveRoad {
                tiles: vec![(25, 10)],
            },
        )
        .unwrap();
        for _ in 0..24 * 3 {
            s.step(&w);
        }
        assert!(matches!(s.vehicles[0].state, State::Lost(_)));
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((24, 10), (26, 10)),
            },
        )
        .unwrap();
        for _ in 0..24 * 6 {
            s.step(&w);
        }
        assert!(
            s.station(b).unwrap().last_pickup.is_some(),
            "got there in the end"
        );
    }

    #[test]
    fn kind_and_carries_follow_freight() {
        let (w, mut s, a, b) = line();
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
        .unwrap();
        let bus = &s.vehicles[0];
        assert_eq!(bus.kind(), VehicleKind::Bus);
        assert_eq!(bus.carries(), Carries::Passengers);
        assert_eq!(bus.capacity, bus.kind().spec().capacity);
        assert!(bus.name.starts_with(bus.kind().spec().name));
        // An old save's truck: freight but no kind. Loading gives it one.
        let mut truck = bus.clone();
        truck.freight = Some(Cargo::Ore);
        let json = serde_json::to_string(&truck)
            .unwrap()
            .replace(r#""kind":"bus","#, "");
        s.vehicles.push(serde_json::from_str(&json).unwrap());
        s.after_load();
        let truck = s.vehicles.last().unwrap();
        assert_eq!(truck.kind(), VehicleKind::Truck);
        assert_eq!(truck.carries(), Carries::Cargo(Cargo::Ore));
    }

    #[test]
    fn specs_hold_todays_values() {
        let bus = VehicleKind::Bus.spec();
        assert_eq!((bus.name, bus.plural), ("BUS", "BUSES"));
        assert_eq!(
            (bus.price, bus.running, bus.capacity),
            (BUS_PRICE, BUS_RUNNING, BUS_CAPACITY)
        );
        assert_eq!(
            (bus.tiles_per_tick(Scale::LEGACY), bus.dwell, bus.stop),
            (0.25, BUS_DWELL, StationKind::Bus)
        );
        let truck = VehicleKind::Truck.spec();
        assert_eq!((truck.name, truck.plural), ("TRUCK", "TRUCKS"));
        assert_eq!(
            (truck.price, truck.running, truck.capacity),
            (TRUCK_PRICE, TRUCK_RUNNING, TRUCK_CAPACITY)
        );
        assert_eq!(
            (truck.tiles_per_tick(Scale::LEGACY), truck.dwell, truck.stop),
            (0.25, BUS_DWELL, StationKind::Truck)
        );
    }

    #[test]
    fn selling_refunds_part_of_the_price() {
        let (w, mut s, a, b) = line();
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
        .unwrap();
        let id = s.vehicles[0].id;
        let r = s.apply(&w, PLAYER, &Command::SellBus { vehicle: id });
        assert_eq!(r, Ok(-BUS_PRICE * BUS_RESALE_PCT / 100));
        assert!(s.vehicles.is_empty());
    }

    #[test]
    fn routes_are_shared_by_their_buses_and_edited_together() {
        let (w, mut s, a, b) = line();
        let spec = RouteSpec::Stops(vec![a, b]);
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: spec.clone(),
            },
        )
        .unwrap();
        s.apply(&w, PLAYER, &Command::BuyBus { route: spec })
            .unwrap();
        assert_eq!(s.routes.len(), 1, "the same stops make the same route");
        let r = s.routes[0].id;
        assert_eq!(s.vehicles_on(r).count(), 2);
        // A third stop on the road, added to the route: both buses get it.
        s.apply(&w, PLAYER, &Command::BuildStation { tile: (25, 10) })
            .unwrap();
        let c = s.stations[2].id;
        s.apply(
            &w,
            PLAYER,
            &Command::EditRoute {
                route: r,
                stops: vec![a, c, b],
            },
        )
        .unwrap();
        assert!(s.vehicles.iter().all(|v| v.route == vec![a, c, b]));
        let del = Command::DeleteRoute { route: r };
        assert_eq!(
            s.quote(&w, PLAYER, &del).unwrap_err().reason,
            "SELL ITS VEHICLES FIRST"
        );
        assert!(s.quote(&w, 1, &del).is_err(), "not theirs");
        // JSON: a number is a route id, a list is stops.
        let by_id: Command =
            serde_json::from_str(&format!(r#"{{"type":"buy_bus","route":{r}}}"#)).unwrap();
        assert_eq!(
            by_id,
            Command::BuyBus {
                route: RouteSpec::Id(r)
            }
        );
        let by_stops: Command =
            serde_json::from_str(r#"{"type":"buy_bus","route":[1,2]}"#).unwrap();
        assert_eq!(
            by_stops,
            Command::BuyBus {
                route: RouteSpec::Stops(vec![1, 2])
            }
        );
        for v in s.vehicles.clone() {
            s.apply(&w, PLAYER, &Command::SellBus { vehicle: v.id })
                .unwrap();
        }
        assert_eq!(s.apply(&w, PLAYER, &del), Ok(0));
        assert!(s.routes.is_empty());
    }

    #[test]
    fn old_saves_get_routes_for_their_buses() {
        let (w, mut s, a, b) = line();
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
        .unwrap();
        s.routes.clear();
        s.vehicles[0].line = 0;
        s.after_load();
        assert_eq!(s.routes.len(), 1);
        assert_eq!(s.vehicles[0].line, s.routes[0].id);
    }

    /// A bus on `a - b` with "load until full" at `a`, standing out its dwell.
    fn waiting_bus() -> (World, Sim, StationId, StationId) {
        let (w, mut s, a, b) = line();
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
        .unwrap();
        let route = s.vehicles[0].line;
        s.apply(
            &w,
            PLAYER,
            &Command::SetWaitFull {
                route,
                stop: 0,
                on: true,
            },
        )
        .unwrap();
        assert!(s.route(route).unwrap().order(0).wait_full);
        assert!(!s.route(route).unwrap().order(1).wait_full);
        for _ in 0..=BUS_DWELL {
            s.step(&w);
        }
        (w, s, a, b)
    }

    #[test]
    fn wait_to_fill_stays_until_full() {
        let (w, mut s, a, _) = waiting_bus();
        assert_eq!(s.vehicles[0].state, State::Waiting);
        // Days pass with a few passengers at a time: it stays and boards them.
        for _ in 0..3 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        let v = &s.vehicles[0];
        assert_eq!((v.state.clone(), v.next), (State::Waiting, 0));
        assert!(v.passengers() < v.capacity);
        // Enough turn up to fill it: it boards them and leaves.
        s.station_mut(a).unwrap().waiting = BUS_CAPACITY;
        s.step(&w);
        let v = &s.vehicles[0];
        assert_eq!(v.passengers(), v.capacity);
        assert_eq!((v.state.clone(), v.next), (State::Driving, 1));
        assert!(
            s.station(a).unwrap().waiting > 0,
            "the rest wait for the next one"
        );
    }

    #[test]
    fn wait_to_fill_gives_up_when_nothing_more_can_come() {
        // Nobody lives near the stop: it doesn't wait at all.
        let (w, mut s, a, b) = line();
        s.houses.retain(|h| h.tile != (12, 11));
        s.after_load();
        let near_a = s.station(a).unwrap().clone();
        assert!(!s.houses.iter().any(|h| s.station_covers(&near_a, h.tile)));
        s.apply(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b]),
            },
        )
        .unwrap();
        let route = s.vehicles[0].line;
        let on = Command::SetWaitFull {
            route,
            stop: 0,
            on: true,
        };
        s.apply(&w, PLAYER, &on).unwrap();
        assert!(!s.can_fill(&s.vehicles[0]));
        for _ in 0..=BUS_DWELL {
            s.step(&w);
        }
        assert_eq!(s.vehicles[0].state, State::Driving);

        // Waiting, then the people go: it leaves by the next day's check.
        let (w, mut s, _, _) = waiting_bus();
        assert_eq!(s.vehicles[0].state, State::Waiting);
        s.houses.clear();
        s.after_load();
        for _ in 0..crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        assert_eq!(s.vehicles[0].next, 1, "left for the next stop");
        assert_ne!(s.vehicles[0].state, State::Waiting);
    }

    #[test]
    fn turning_the_order_off_lets_a_waiting_vehicle_go() {
        let (w, mut s, _, _) = waiting_bus();
        let route = s.vehicles[0].line;
        s.apply(
            &w,
            PLAYER,
            &Command::SetWaitFull {
                route,
                stop: 0,
                on: false,
            },
        )
        .unwrap();
        assert!(
            s.route(route).unwrap().orders.is_empty(),
            "all off saves nothing"
        );
        s.step(&w);
        assert_eq!(s.vehicles[0].state, State::Driving);
        // Only the owner, and only stops on the route.
        let bad = Command::SetWaitFull {
            route,
            stop: 2,
            on: true,
        };
        assert!(s.quote(&w, PLAYER, &bad).is_err());
        let theirs = Command::SetWaitFull {
            route,
            stop: 0,
            on: true,
        };
        assert_eq!(
            s.quote(&w, 1, &theirs).unwrap_err().reason,
            "NOT YOUR ROUTE"
        );
    }

    #[test]
    fn orders_follow_their_stops_when_the_route_is_edited() {
        let (w, mut s, a, b) = waiting_bus();
        let route = s.vehicles[0].line;
        s.apply(&w, PLAYER, &Command::BuildStation { tile: (25, 10) })
            .unwrap();
        let c = s.stations[2].id;
        s.apply(
            &w,
            PLAYER,
            &Command::EditRoute {
                route,
                stops: vec![c, b, a],
            },
        )
        .unwrap();
        let r = s.route(route).unwrap();
        assert_eq!(
            (0..3).map(|i| r.order(i).wait_full).collect::<Vec<_>>(),
            vec![false, false, true]
        );
        // The bus waiting at `a` still waits there.
        assert_eq!(s.vehicles[0].next, 2);
        assert_eq!(s.vehicles[0].state, State::Waiting);
        // Removing a stop moves the later stops' orders up with them.
        let bus = s.vehicles[0].id;
        s.apply(&w, PLAYER, &Command::SellBus { vehicle: bus })
            .unwrap();
        let on_b = Command::SetWaitFull {
            route,
            stop: 1,
            on: true,
        };
        s.apply(&w, PLAYER, &on_b).unwrap();
        s.apply(&w, PLAYER, &Command::RemoveStation { station: c })
            .unwrap();
        let r = s.route(route).unwrap();
        assert_eq!(r.stops, vec![b, a]);
        assert!(r.order(0).wait_full && r.order(1).wait_full);
    }

    #[test]
    fn old_saves_have_no_orders_and_saves_without_orders_are_unchanged() {
        let (w, mut s, a, b) = line();
        s.apply(&w, PLAYER, &Command::CreateRoute { stops: vec![a, b] })
            .unwrap();
        let json = serde_json::to_string(&s.routes[0]).unwrap();
        assert!(!json.contains("orders"), "{json}");
        let old: crate::sim::routes::Route = serde_json::from_str(&json).unwrap();
        assert!(!old.order(0).wait_full && !old.order(1).wait_full);
        // Commands that existed before keep their JSON.
        let edit = Command::EditRoute {
            route: 1,
            stops: vec![a, b],
        };
        assert_eq!(
            serde_json::to_string(&edit).unwrap(),
            format!(r#"{{"type":"edit_route","route":1,"stops":[{a},{b}]}}"#)
        );
        let set: Command =
            serde_json::from_str(r#"{"type":"set_wait_full","route":1,"stop":0,"on":true}"#)
                .unwrap();
        assert_eq!(
            set,
            Command::SetWaitFull {
                route: 1,
                stop: 0,
                on: true
            }
        );
    }

    #[test]
    fn trucks_wait_for_cargo_made_in_reach_and_not_for_other_cargo() {
        use crate::sim::industry::IndustryKind;
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 0);
        s.industries.clear();
        s.houses.clear();
        s.roads = crate::sim::roads::Roads::new(w.size);
        s.after_load();
        s.add_industry(IndustryKind::Mine, (14, 12));
        s.add_industry(IndustryKind::Smelter, (43, 12));
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((8, 10), (46, 10)),
            },
        )
        .unwrap();
        for t in [(12, 10), (42, 10)] {
            s.apply(&w, PLAYER, &Command::BuildTruckStop { tile: t })
                .unwrap();
        }
        let (mine, smelter) = (s.stations[0].id, s.stations[1].id);
        s.apply(
            &w,
            PLAYER,
            &Command::BuyTruck {
                route: RouteSpec::Stops(vec![mine, smelter]),
                cargo: Cargo::Ore,
            },
        )
        .unwrap();
        let route = s.vehicles[0].line;
        for stop in [0, 1] {
            s.apply(
                &w,
                PLAYER,
                &Command::SetWaitFull {
                    route,
                    stop,
                    on: true,
                },
            )
            .unwrap();
        }
        for _ in 0..=BUS_DWELL {
            s.step(&w);
        }
        assert_eq!(s.vehicles[0].state, State::Waiting, "ore is mined nearby");
        // It leaves full once the mine has made enough.
        let mut ticks = 0;
        while s.vehicles[0].state == State::Waiting {
            s.step(&w);
            ticks += 1;
            assert!(ticks < 40 * crate::sim::TICKS_PER_DAY, "never filled");
        }
        assert_eq!(s.vehicles[0].passengers(), TRUCK_CAPACITY);
        // At the smelter nothing makes ore: it unloads and goes straight back.
        while s.vehicles[0].next == 1 && s.vehicles[0].state != State::Waiting {
            s.step(&w);
            ticks += 1;
            assert!(ticks < 80 * crate::sim::TICKS_PER_DAY, "never got back");
        }
        assert_eq!(s.vehicles[0].next, 0);
    }
}
