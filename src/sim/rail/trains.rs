//! Trains in the sim: buying, planning the way to the next stop, reserving
//! track through the signals API, moving, and calling at stations. The data
//! and motion maths are in `train.rs`; the design is in `docs/ai/rail.md`
//! ("Trains").
//!
//! One `Vehicle` of kind `Train` per train, its `train` field holding the
//! consist and where it is. The stop-call logic (`vehicles.rs`) is shared
//! with buses and trucks: dwell, "wait to fill", leaving for the next stop.

use super::graph::{TrackGraph, TrackNode};
use super::signals::SignalKind;
use super::train::{CarKind, Fit, MAX_CARS, MONO_CARS, Train, TrainGraph, monorail_preset};
use super::{Dir8, RailState, TrackKind, grade};
use crate::sim::command::Refusal;
use crate::sim::company::{Category, CompanyId};
use crate::sim::economy::*;
use crate::sim::grid::Tile;
use crate::sim::path::{astar, cap_for};
use crate::sim::routes::RouteSpec;
use crate::sim::stations::{PlatformStop, StationId, StationKind};
use crate::sim::vehicles::{Load, State, Vehicle, VehicleId, VehicleKind};
use crate::sim::{Sim, TICKS_PER_DAY};
use crate::world::World;

mod tram;

/// Extra cost, in metres, of a path that ends at a platform another train is
/// standing at (so a free platform is preferred).
const OCCUPIED_M: u32 = 3_000;
/// Extra cost of turning round at a station instead of running on.
const REVERSE_M: u32 = 60;

/// What a train is doing, for the UI.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrainStatus {
    /// Standing at a station, loading.
    AtStop,
    /// Under way.
    Running,
    /// Stopped at a red signal.
    WaitingAtSignal,
    /// Stopped because track ahead is held by another train.
    WaitingForTrack,
    /// No way to its next stop; it keeps trying.
    NoRoute,
}

/// One car, for the inspector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CarView {
    pub kind: CarKind,
    pub carried: u32,
    pub capacity: u32,
}

/// What the UI shows of a train.
#[derive(Clone, Debug)]
pub struct TrainView {
    pub status: TrainStatus,
    pub speed_kmh: f32,
    pub top_speed_kmh: f32,
    pub length_m: f32,
    pub cars: Vec<CarView>,
}

impl Sim {
    /// What a locomotive with these cars costs today.
    pub fn train_price(&self, cars: &[CarKind]) -> Money {
        self.power_price(cars, false)
            + cars
                .iter()
                .map(|c| self.price(Price::Car(c.class())))
                .sum::<Money>()
    }

    /// The locomotive (a monorail's driving car) of a train with these cars,
    /// new, or its yearly running cost.
    fn power_price(&self, cars: &[CarKind], running: bool) -> Money {
        let track = cars.first().map(|c| c.track());
        self.price(match (track, running) {
            (Some(TrackKind::Monorail), false) => Price::MonoPower,
            (Some(TrackKind::Monorail), true) => Price::MonoPowerRunning,
            // A tram is its one car; its price is the vehicle's.
            (Some(TrackKind::Tram), false) => Price::Vehicle(VehicleKind::Tram),
            (Some(TrackKind::Tram), true) => Price::Running(VehicleKind::Tram),
            (_, false) => Price::Vehicle(VehicleKind::Train),
            (_, true) => Price::Running(VehicleKind::Train),
        })
    }

    /// What a vehicle is worth new today (a train: locomotive and cars).
    pub fn vehicle_value(&self, v: &Vehicle) -> Money {
        let base = self.price(Price::Vehicle(v.kind()));
        match &v.train {
            Some(t) => {
                let kinds: Vec<CarKind> = t.cars.iter().map(|c| c.kind).collect();
                self.power_price(&kinds, false)
                    + t.cars
                        .iter()
                        .map(|c| self.price(Price::Car(c.kind.class())))
                        .sum::<Money>()
            }
            None => base,
        }
    }

    /// A vehicle's yearly running cost (a train: locomotive and cars).
    pub fn running_cost(&self, v: &Vehicle) -> Money {
        let base = self.price(Price::Running(v.kind()));
        match &v.train {
            Some(t) => {
                let kinds: Vec<CarKind> = t.cars.iter().map(|c| c.kind).collect();
                self.power_price(&kinds, true)
                    + t.cars
                        .iter()
                        .map(|c| self.price(Price::CarRunning(c.kind.class())))
                        .sum::<Money>()
            }
            None => base,
        }
    }

    // ---- stations and routes ----

    /// Platform stops of `id` for a train `length_m` long, with a tile of
    /// slack so the tail is always on the platform's track.
    fn train_stops(&self, id: StationId, length_m: f32) -> Vec<PlatformStop> {
        if self.is_tram_stop(id) {
            return self.tram_stops(id, length_m + self.scale.metres(1.0));
        }
        self.platform_stops(id, length_m + self.scale.metres(1.0))
    }

    /// Whether a train of `length_m` running on `track` fits a platform of
    /// `id` (a monorail only stops at monorail stations; a tram at a road
    /// stop on tram track).
    fn train_fits_at(&self, id: StationId, length_m: f32, track: TrackKind) -> bool {
        if track == TrackKind::Tram {
            return self.is_tram_stop(id) && !self.train_stops(id, length_m).is_empty();
        }
        self.station_track(id) == Some(track)
            && self.train_fits(id, length_m + self.scale.metres(1.0))
    }

    /// Whether a train can run from station `a` to station `b`: some stop of
    /// `a` (as it stands, or turned round) has track to a platform of `b`.
    pub fn rail_connected(&self, a: StationId, b: StationId) -> bool {
        let (Some(_), Some(sb)) = (self.station(a), self.station(b)) else {
            return false;
        };
        let g = TrackGraph {
            rail: &self.rail,
            scale: self.scale,
            size: self.size,
        };
        let goals: std::collections::BTreeSet<Tile> = sb
            .platforms
            .iter()
            .flat_map(|p| p.headings().into_iter().filter_map(|h| p.stop_tile(h)))
            .collect();
        let mut starts: Vec<TrackNode> = self
            .platform_stops(a, 0.0)
            .into_iter()
            .map(|s| s.node)
            .collect();
        starts.extend(starts.clone().into_iter().map(RailState::reversed));
        starts
            .into_iter()
            .any(|s| goals.iter().any(|&goal| g.route(s, goal).is_some()))
    }

    /// Where a new train of `length_m` can stand at station `id`: the first
    /// platform stop whose tiles nobody holds.
    fn free_stop(&self, id: StationId, length_m: f32) -> Option<PlatformStop> {
        self.train_stops(id, length_m).into_iter().find(|s| {
            let path = stop_trail(s);
            s.tiles.iter().all(|&t| self.rail.held_by(t).is_none())
                && self.rail.needed(&path, &|_| false).is_ok()
        })
    }

    /// Whether `train` could run these stops: each has a platform for it.
    pub(in crate::sim) fn train_fits_stops(&self, stops: &[StationId], train: &Train) -> bool {
        if train.is_tram() && self.tram_route(stops).is_err() {
            return false;
        }
        stops
            .iter()
            .all(|&s| self.train_fits_at(s, train.length_m(), train.track()))
    }

    // ---- buying ----

    /// `Command::BuyTrain`: a locomotive and these cars, at the route's first
    /// stop.
    pub(in crate::sim) fn quote_buy_train(
        &self,
        company: CompanyId,
        route: &RouteSpec,
        cars: &[CarKind],
    ) -> Result<Money, Refusal> {
        let train = Train::new(cars);
        if train.track() == TrackKind::Monorail {
            if cars != monorail_preset().as_slice() {
                return Err(Refusal::new(format!(
                    "A MONORAIL IS ITS DRIVING CAR AND {MONO_CARS} MONORAIL CARS"
                )));
            }
        } else if cars.is_empty()
            || cars.len() > MAX_CARS
            || cars.iter().any(|c| c.track() != TrackKind::Heavy)
        {
            return Err(Refusal::new(format!(
                "A TRAIN TAKES 1 TO {MAX_CARS} CARS BEHIND ITS LOCOMOTIVE"
            )));
        }
        let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
        self.check_route(company, &stops).map_err(Refusal::new)?;
        if self.stops_kind(&stops) != Some(StationKind::Rail) {
            return Err(Refusal::new("TRAINS NEED RAIL STATIONS"));
        }
        for &c in cars {
            if let CarKind::Wagon(cargo) = c
                && !self.route_cargoes(&stops).contains(&cargo)
            {
                return Err(Refusal::new(format!(
                    "NO STOP ON THIS ROUTE BOTH GETS AND TAKES {}",
                    cargo.name()
                )));
            }
        }
        for &s in &stops {
            let name = self.station(s).map_or("?", |s| s.name.as_str());
            if self.station_track(s) != Some(train.track()) {
                return Err(Refusal::new(format!(
                    "{name} IS NOT A {} STATION",
                    train.track().name()
                )));
            }
            if !self.train_fits_at(s, train.length_m(), train.track()) {
                return Err(Refusal::new(format!(
                    "NO PLATFORM AT {name} FITS THIS TRAIN"
                )));
            }
        }
        if self.free_stop(stops[0], train.length_m()).is_none() {
            let name = self.station(stops[0]).map_or("?", |s| s.name.as_str());
            return Err(Refusal::new(format!("NO FREE PLATFORM AT {name}")));
        }
        Ok(self.train_price(cars))
    }

    /// Buys the train `quote_buy_train` priced.
    pub(in crate::sim) fn apply_buy_train(
        &mut self,
        company: CompanyId,
        route: &RouteSpec,
        cars: &[CarKind],
    ) {
        let line = self.resolve_route(company, route);
        let opens = self.vehicles_on(line).next().is_none();
        self.spawn_train(company, line, cars);
        if opens {
            let stops = self.route(line).expect("resolved").stops.clone();
            let tile = self.station(stops[0]).map(|s| s.tile);
            let text = format!(
                "{} OPENS A TRAIN ROUTE: {}",
                self.company(company).name,
                self.route_summary(&stops)
            );
            self.post(
                crate::sim::news::NewsKind::Company,
                text,
                Some(company),
                tile,
            );
        }
    }

    /// A new train standing at its route's first stop, about to load.
    fn spawn_train(
        &mut self,
        owner: CompanyId,
        line: crate::sim::routes::RouteId,
        cars: &[CarKind],
    ) -> VehicleId {
        let mut train = Train::new(cars);
        let kind = if train.is_tram() {
            VehicleKind::Tram
        } else {
            VehicleKind::Train
        };
        let spec = kind.spec();
        let route = self.route(line).expect("checked").stops.clone();
        let stop = self.free_stop(route[0], train.length_m()).expect("checked");
        let id = self.next_vehicle_id;
        self.next_vehicle_id += 1;
        let number = self
            .vehicles
            .iter()
            .filter(|v| v.owner == owner && v.kind == kind)
            .count()
            + 1;
        train.trail = stop_trail(&stop);
        let d = train.dists(self.scale);
        train.head = d[d.len() - 1];
        train.prev_head = train.head;
        train.reserved = train.trail.len() - 1;
        self.rail
            .try_reserve(id, &train.trail)
            .expect("the stop was free");
        let (p, tan) = train.point_at(self.scale, train.head);
        let heading = tan[1].atan2(tan[0]);
        let capacity = train.capacity();
        self.vehicles.push(Vehicle {
            id,
            owner,
            name: format!(
                "{} {number}",
                if train.track() == TrackKind::Monorail {
                    "MONORAIL"
                } else {
                    spec.name
                }
            ),
            kind,
            line,
            route,
            next: 0,
            state: State::Loading(spec.dwell),
            pos: p,
            prev: p,
            heading,
            prev_heading: heading,
            waypoints: Vec::new(),
            path: Vec::new(),
            cargo: Vec::new(),
            capacity,
            freight: None,
            profit_this_year: 0,
            profit_last_year: 0,
            bought_day: self.day(),
            train: Some(Box::new(train)),
        });
        let i = self.vehicles.len() - 1;
        self.call_at(i);
        id
    }

    /// A train goes: its tiles are let go.
    pub(in crate::sim) fn release_train(&mut self, id: VehicleId) {
        self.rail.release_all(id);
    }

    // ---- one tick ----

    /// One tick for train `i` (its `prev` is already set). Returns false if
    /// the track under it is gone and it is wrecked.
    pub(in crate::sim) fn train_tick(&mut self, i: usize, world: &World) -> bool {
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
        if matches!(self.vehicles[i].state, State::Driving | State::Lost(_)) {
            return self.train_motion(i, world);
        }
        true
    }

    /// Reserve, accelerate or brake, move, let go of what the tail cleared,
    /// and arrive.
    fn train_motion(&mut self, i: usize, world: &World) -> bool {
        let scale = self.scale;
        let id = self.vehicles[i].id;
        let Some(mut t) = self.vehicles[i].train.take() else {
            return true;
        };
        if t.seen_rail != self.versions.rail {
            t.seen_rail = self.versions.rail;
            match t.check(&self.rail) {
                Fit::Wreck => {
                    self.vehicles[i].train = Some(t);
                    return false;
                }
                Fit::Replan => {
                    t.truncate_plan();
                    self.vehicles[i].state = State::Lost(self.tick);
                }
                Fit::Ok => {}
            }
        }
        // A train holding `tile` runs the way we would come back along it.
        let vehicles = &self.vehicles;
        let head_on = |tile: Tile, by: VehicleId, heading: Dir8| {
            vehicles
                .iter()
                .find(|o| o.id == by)
                .and_then(|o| o.train.as_ref())
                .is_some_and(|o| {
                    o.trail[o.cleared.min(o.trail.len() - 1)..]
                        .iter()
                        .any(|n| n.0 == tile && n.1 == heading.opposite())
                })
        };
        if t.reserved + 1 < t.trail.len()
            && reserve_ahead(&mut self.rail, id, &mut t, scale, &head_on).is_err()
        {
            // The route runs against a signal or off the track: plan again.
            t.truncate_plan();
            self.vehicles[i].state = State::Lost(self.tick);
        }
        t.blocked = t.reserved + 1 < t.trail.len();
        t.prev_head = t.head;
        let d = t.dists(scale);
        let stop_at = t.limit(scale, &d);
        let climb = |tile: Tile, dir: Dir8| {
            let (dx, dz) = dir.offset();
            let (x, z) = (tile.0 as f32 + 0.5, tile.1 as f32 + 0.5);
            let up = world.height_at(x + dx as f32, z + dz as f32) > world.height_at(x, z);
            let g = grade(world, tile, dir);
            if up { g } else { -g }
        };
        let cap = t.speed_cap(&d, stop_at, &climb);
        t.advance(cap, stop_at);
        if t.clear_tail(scale) {
            let keep = t.keep();
            for tile in self.rail.held_tiles(id) {
                if !keep.contains(&tile) {
                    self.rail.release(id, &[tile]);
                }
            }
        }
        let arrived = t.dest && t.at_end(scale);
        let (p, tan) = t.point_at(scale, t.head);
        let v = &mut self.vehicles[i];
        v.pos = p;
        v.heading = tan[1].atan2(tan[0]);
        v.train = Some(t);
        if arrived {
            self.call_at(i);
        }
        true
    }

    /// Plans the way to the next stop (turning round first if that is
    /// shorter and the train stands where it may) and sets off, or gets lost.
    pub(in crate::sim) fn train_depart(&mut self, i: usize) {
        let (id, target) = (self.vehicles[i].id, self.vehicles[i].target());
        let Some(mut t) = self.vehicles[i].train.take() else {
            return;
        };
        t.truncate_plan();
        let stops = self.train_stops(target, t.length_m());
        let plan = self.plan_leg(id, &t, &stops);
        match plan {
            Some((turned, path)) => {
                if turned {
                    *t = self
                        .turned_train(&t)
                        .expect("planned from the turned-round train");
                }
                t.trail.extend(path.into_iter().skip(1));
                t.dest = true;
                t.blocked = false;
                self.vehicles[i].state = State::Driving;
            }
            None => {
                self.vehicles[i].state = State::Lost(self.tick + TICKS_PER_DAY);
            }
        }
        self.vehicles[i].train = Some(t);
    }

    /// The train turned round, if it stands somewhere it may.
    fn turned_train(&self, t: &Train) -> Option<Train> {
        let at = t.trail.last()?.0;
        let may = self.platform_at(at).is_some() || self.rail.dead_end(at) || self.tram_stop_at(at);
        if may {
            t.turned_round(self.scale)
        } else {
            None
        }
    }

    /// The cheapest way from the train's last node (or from its turned-round
    /// end) to one of `stops`: whether it turns first, and the path from the
    /// node it starts at.
    fn plan_leg(
        &self,
        id: VehicleId,
        t: &Train,
        stops: &[PlatformStop],
    ) -> Option<(bool, Vec<TrackNode>)> {
        let g = TrainGraph {
            rail: &self.rail,
            scale: self.scale,
            size: self.size,
        };
        let cap = cap_for(self.size, 50_000);
        let held = |s: &PlatformStop| {
            s.tiles
                .iter()
                .any(|&tl| self.rail.held_by(tl).is_some_and(|h| h != id))
        };
        let from = |start: TrackNode| {
            stops
                .iter()
                .filter_map(|s| {
                    let path = astar(&g, start, s.node, cap)?;
                    let busy = if held(s) { OCCUPIED_M } else { 0 };
                    Some((g.cost_of(&path) + busy, path))
                })
                .min_by_key(|(c, _)| *c)
        };
        let ahead = t.trail.last().copied().and_then(from);
        let back = self
            .turned_train(t)
            .and_then(|r| r.trail.last().copied())
            .and_then(from)
            .map(|(c, p)| (c + REVERSE_M, p));
        match (ahead, back) {
            (Some((a, pa)), Some((b, pb))) => Some(if b < a { (true, pb) } else { (false, pa) }),
            (Some((_, p)), None) => Some((false, p)),
            (None, Some((_, p))) => Some((true, p)),
            (None, None) => None,
        }
    }

    // ---- at a station ----

    /// A train at a stop: what it brought for here is delivered and paid for
    /// car by car, then it loads what is waiting, and stands for its dwell.
    pub(in crate::sim) fn train_call_at(&mut self, i: usize) {
        let today = self.day();
        let (owner, sid) = (self.vehicles[i].owner, self.vehicles[i].target());
        let Some(here) = self.station(sid).map(|s| s.tile) else {
            // The stop is gone: skip it.
            let v = &mut self.vehicles[i];
            v.next = (v.next + 1) % v.route.len();
            v.state = State::Loading(0);
            return;
        };
        let Some(mut t) = self.vehicles[i].train.take() else {
            return;
        };
        let mut income: Money = 0;
        for car in &mut t.cars {
            let what = car.kind.carries();
            let takes = self
                .station(sid)
                .is_some_and(|s| self.station_accepts(s, what));
            if takes {
                car.cargo.retain(|l| {
                    if l.from == sid {
                        return true;
                    }
                    income += self.station_unload(sid, what, l.from, l.count, today - l.day);
                    false
                });
            }
        }
        self.load_cars(&mut t, sid, owner);
        let v = &mut self.vehicles[i];
        v.train = Some(t);
        v.state = State::Loading(v.kind.spec().dwell);
        v.profit_this_year += income;
        if income > 0 {
            self.company_mut(owner).book(Category::Income, income);
            self.events.push(crate::sim::Event::Income {
                company: owner,
                tile: here,
                amount: income,
            });
        }
    }

    /// Every car with room takes what is waiting at `sid` for it.
    fn load_cars(&mut self, t: &mut Train, sid: StationId, owner: CompanyId) {
        let today = self.day();
        for car in &mut t.cars {
            let room = car.room();
            if room == 0 {
                continue;
            }
            let n = self.station_load(sid, owner, car.kind.carries(), room);
            if n == 0 {
                continue;
            }
            match car
                .cargo
                .iter_mut()
                .find(|l| l.from == sid && l.day == today)
            {
                Some(l) => l.count += n,
                None => car.cargo.push(Load {
                    from: sid,
                    count: n,
                    day: today,
                }),
            }
        }
    }

    /// Train `i` loads whatever has arrived for it (while it waits to fill).
    pub(in crate::sim) fn train_board(&mut self, i: usize) {
        let (owner, sid) = (self.vehicles[i].owner, self.vehicles[i].target());
        if let Some(mut t) = self.vehicles[i].train.take() {
            self.load_cars(&mut t, sid, owner);
            self.vehicles[i].train = Some(t);
        }
    }

    /// Whether a waiting train has room in a car that more can still come
    /// for.
    pub(in crate::sim) fn train_can_fill(&self, v: &Vehicle) -> bool {
        v.train.as_ref().is_some_and(|t| {
            t.cars
                .iter()
                .any(|c| c.room() > 0 && self.can_fill_what(v.owner, v.target(), c.kind.carries()))
        })
    }

    // ---- the UI ----

    /// What the inspector shows of a train.
    pub fn train_view(&self, v: &Vehicle) -> Option<TrainView> {
        let t = v.train.as_ref()?;
        let status = match v.state {
            State::Loading(_) | State::Waiting => TrainStatus::AtStop,
            State::Lost(_) if t.speed < 0.1 => TrainStatus::NoRoute,
            _ if t.speed < 0.1 && t.blocked => {
                let next = t.trail.get(t.reserved + 1).copied();
                match next {
                    Some(n)
                        if self.rail.signal(n).is_some()
                            && self.rail.aspect(n, Some(v.id))
                                == crate::sim::rail::signals::Aspect::Red =>
                    {
                        TrainStatus::WaitingAtSignal
                    }
                    _ => TrainStatus::WaitingForTrack,
                }
            }
            _ => TrainStatus::Running,
        };
        Some(TrainView {
            status,
            speed_kmh: t.speed_kmh(),
            top_speed_kmh: t.top_speed() * 3.6,
            length_m: t.length_m(),
            cars: t
                .cars
                .iter()
                .map(|c| CarView {
                    kind: c.kind,
                    carried: c.carried(),
                    capacity: c.kind.capacity(),
                })
                .collect(),
        })
    }

    /// Takes wrecked trains (their track was lifted from under them) off the
    /// map, with a line of news.
    pub(in crate::sim) fn wreck_trains(&mut self, wrecked: &[VehicleId]) {
        for &id in wrecked {
            let Some(v) = self.vehicle(id) else { continue };
            let (owner, name) = (v.owner, v.name.clone());
            let tile = self.vehicle_tile(v);
            self.release_train(id);
            self.vehicles.retain(|v| v.id != id);
            let text = format!(
                "{} {name} WRECKED: TRACK LIFTED UNDER IT",
                self.company(owner).name
            );
            self.post(
                crate::sim::news::NewsKind::Warning,
                text,
                Some(owner),
                Some(tile),
            );
        }
    }
}

/// The trail of a train standing at a platform stop: its tiles, tail first,
/// all heading the stop's way.
fn stop_trail(s: &PlatformStop) -> Vec<TrackNode> {
    // Each node's heading is the way it is entered from the tile behind
    // (all the stop's own for a straight platform; a tram stop may stand
    // after a corner). The tail has nothing behind: it takes the next one's.
    let rev: Vec<Tile> = s.tiles.iter().rev().copied().collect();
    (0..rev.len())
        .map(|i| {
            let heading = match (i.checked_sub(1), rev.get(i + 1)) {
                (Some(p), _) => Dir8::between(rev[p], rev[i]),
                (None, Some(&n)) => Dir8::between(rev[i], n),
                (None, None) => None,
            };
            (rev[i], heading.unwrap_or(s.node.1))
        })
        .collect()
}

/// Reserves as much of the planned route as it can: the whole way to the
/// stop, or failing that up to the last place it could wait (just before a
/// signal) -- but never when a train coming the other way holds track on its
/// route (`head_on`): two trains in a single-track section is a deadlock, so
/// it waits where it is until the way is clear. `Err` if the route can't be
/// run (against a signal, off the track).
fn reserve_ahead(
    rail: &mut RailState,
    id: VehicleId,
    t: &mut Train,
    scale: crate::world::Scale,
    head_on: &dyn Fn(Tile, VehicleId, Dir8) -> bool,
) -> Result<(), super::signals::ReserveError> {
    let d = t.dists(scale);
    let cur = t.front_index(scale, &d);
    let last = t.trail.len() - 1;
    // Trains can only wait for sure at a signal; a tram has no signals and
    // waits anywhere in the street, which lets it clear a stop for another.
    let anywhere = t.is_tram();
    let places: Vec<usize> = (t.reserved + 1..=last)
        .rev()
        .filter(|&m| m == last || anywhere || rail.cut(t.trail[m].0, t.trail[m + 1].1))
        .collect();
    for m in places {
        let path = &t.trail[cur.min(m)..=m];
        let need = rail.needed(path, &|_| false)?;
        let held: Vec<(Tile, VehicleId)> = need
            .iter()
            .filter_map(|&tile| rail.held_by(tile).filter(|&h| h != id).map(|h| (tile, h)))
            .collect();
        if !held.is_empty() {
            let facing = |tile: Tile, by: VehicleId| {
                path.iter()
                    .filter(|n| n.0 == tile)
                    .any(|n| head_on(tile, by, n.1))
            };
            if held.iter().any(|&(tile, by)| facing(tile, by)) {
                return Ok(());
            }
            continue;
        }
        rail.try_reserve_with(id, path, &|_| false)
            .expect("checked free");
        for j in cur.max(1)..=m {
            let n = t.trail[j];
            if rail.cut(t.trail[j - 1].0, n.1) && rail.signal(n) == Some(SignalKind::Block) {
                let b = rail.block_tiles(n.0);
                if !t.blocks.contains(&b) {
                    t.blocks.push(b);
                }
            }
        }
        t.reserved = m;
        return Ok(());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
