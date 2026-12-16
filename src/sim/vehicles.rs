//! Buses: they drive their route of stops in a loop, along the road network,
//! picking passengers up and dropping them off for fares.

use super::Sim;
use super::company::{Category, CompanyId};
use super::economy::*;
use super::industry::Cargo;
use super::roads::Tile;
use super::stations::{StationId, StationKind};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

pub type VehicleId = u32;

/// How far right of the road's centre line buses drive, in tiles.
pub const LANE_OFFSET: f32 = 0.14;

/// What sort of vehicle something is. Buses carry passengers; trucks carry
/// one cargo.
#[allow(dead_code)] // A0 contract for the Wave 0 tracks; drop once a caller lands.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind {
    #[default]
    Bus,
    Truck,
}

/// The fixed facts about a kind of vehicle. Prices here are base values; read
/// what a company actually pays through `Sim::price`.
#[allow(dead_code)] // A0 contract for the Wave 0 tracks; drop once a caller lands.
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
    /// Tiles it drives per tick (one hour).
    pub speed: f32,
    /// Ticks it stands at a stop to unload and load.
    pub dwell: u32,
    /// The kind of stop it calls at.
    pub stop: StationKind,
}

#[allow(dead_code)] // A0 contract for the Wave 0 tracks; drop once a caller lands.
const BUS: VehicleSpec = VehicleSpec {
    name: "BUS",
    plural: "BUSES",
    price: BUS_PRICE,
    running: BUS_RUNNING,
    capacity: BUS_CAPACITY,
    speed: BUS_SPEED,
    dwell: BUS_DWELL,
    stop: StationKind::Bus,
};

#[allow(dead_code)] // A0 contract for the Wave 0 tracks; drop once a caller lands.
const TRUCK: VehicleSpec = VehicleSpec {
    name: "TRUCK",
    plural: "TRUCKS",
    price: TRUCK_PRICE,
    running: TRUCK_RUNNING,
    capacity: TRUCK_CAPACITY,
    speed: BUS_SPEED,
    dwell: BUS_DWELL,
    stop: StationKind::Truck,
};

#[allow(dead_code)] // A0 contract for the Wave 0 tracks; drop once a caller lands.
impl VehicleKind {
    pub const ALL: [VehicleKind; 2] = [VehicleKind::Bus, VehicleKind::Truck];

    pub fn spec(self) -> &'static VehicleSpec {
        match self {
            VehicleKind::Bus => &BUS,
            VehicleKind::Truck => &TRUCK,
        }
    }
}

/// What a vehicle carries: passengers, or tonnes of one cargo.
#[allow(dead_code)] // A0 contract for the Wave 0 tracks; drop once a caller lands.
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
}

/// Passengers on board who got on at the same stop on the same day.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Load {
    pub from: StationId,
    pub count: u32,
    pub day: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: VehicleId,
    pub owner: CompanyId,
    /// "BUS 3": numbered per company.
    pub name: String,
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
    /// Trucks: the cargo it carries (buses carry passengers).
    #[serde(default)]
    pub freight: Option<super::industry::Cargo>,
    pub profit_this_year: Money,
    pub profit_last_year: Money,
    pub bought_day: u64,
}

impl Vehicle {
    /// What sort of vehicle it is (a truck if it carries freight).
    #[allow(dead_code)] // A0 contract; drop once a caller lands.
    pub fn kind(&self) -> VehicleKind {
        match self.freight {
            Some(_) => VehicleKind::Truck,
            None => VehicleKind::Bus,
        }
    }

    /// Passengers, or the one cargo it is set to carry.
    #[allow(dead_code)] // A0 contract; drop once a caller lands.
    pub fn carries(&self) -> Carries {
        match self.freight {
            Some(c) => Carries::Cargo(c),
            None => Carries::Passengers,
        }
    }

    pub fn passengers(&self) -> u32 {
        self.cargo.iter().map(|l| l.count).sum()
    }

    pub fn target(&self) -> StationId {
        self.route[self.next % self.route.len()]
    }
}

/// Shortest road path between two tiles (both ends included), over everyone's roads.
pub fn find_path(sim: &Sim, from: Tile, to: Tile) -> Option<Vec<Tile>> {
    if !sim.roads.has(from) || !sim.roads.has(to) {
        return None;
    }
    if from == to {
        return Some(vec![from]);
    }
    let h = |t: Tile| t.0.abs_diff(to.0) + t.1.abs_diff(to.1);
    let mut open = BinaryHeap::new();
    let mut came: HashMap<Tile, Tile> = HashMap::new();
    let mut cost: HashMap<Tile, u32> = HashMap::new();
    cost.insert(from, 0);
    open.push(Reverse((h(from), 0u32, from)));
    let mut expanded = 0;
    while let Some(Reverse((_, g, t))) = open.pop() {
        if t == to {
            let mut path = vec![t];
            let mut at = t;
            while let Some(&p) = came.get(&at) {
                path.push(p);
                at = p;
            }
            path.reverse();
            return Some(path);
        }
        if cost.get(&t).is_some_and(|&c| c < g) {
            continue;
        }
        expanded += 1;
        if expanded > 400_000 {
            return None;
        }
        for n in sim.roads.neighbours(t) {
            let ng = g + 1;
            if cost.get(&n).is_none_or(|&c| ng < c) {
                cost.insert(n, ng);
                came.insert(n, t);
                open.push(Reverse((ng + h(n), ng, n)));
            }
        }
    }
    None
}

/// The points a bus drives through along `path`: each tile's centre, moved into
/// the right-hand lane (mitred at corners so turns are smooth).
pub fn lane_points(path: &[Tile]) -> Vec<[f32; 2]> {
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
            [c[0] + off[0] * LANE_OFFSET, c[1] + off[1] * LANE_OFFSET]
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
            if find_path(self, a.0, b.0).is_none() {
                return Err(format!("NO ROAD FROM {} TO {}", a.1, b.1));
            }
        }
        Ok(())
    }

    /// A new vehicle on route `line` (a truck if it carries `freight`),
    /// standing at its first stop, about to load.
    pub(super) fn spawn_vehicle(
        &mut self,
        owner: CompanyId,
        line: super::routes::RouteId,
        freight: Option<super::industry::Cargo>,
    ) -> VehicleId {
        let route = self.route(line).expect("checked").stops.clone();
        let id = self.next_vehicle_id;
        self.next_vehicle_id += 1;
        let number = self
            .vehicles
            .iter()
            .filter(|v| v.owner == owner && v.freight.is_some() == freight.is_some())
            .count()
            + 1;
        let (kind, capacity) = match freight {
            Some(_) => ("TRUCK", TRUCK_CAPACITY),
            None => ("BUS", BUS_CAPACITY),
        };
        let tile = self.station(route[0]).expect("checked").tile;
        let p = [tile.0 as f32 + 0.5, tile.1 as f32 + 0.5];
        self.vehicles.push(Vehicle {
            id,
            owner,
            name: format!("{kind} {number}"),
            line,
            route,
            next: 0,
            state: State::Loading(BUS_DWELL),
            pos: p,
            prev: p,
            heading: 0.0,
            prev_heading: 0.0,
            waypoints: Vec::new(),
            path: Vec::new(),
            cargo: Vec::new(),
            capacity,
            freight,
            profit_this_year: 0,
            profit_last_year: 0,
            bought_day: self.day(),
        });
        // Loading starts with the arrival bookkeeping (it is "at" its first stop).
        let i = self.vehicles.len() - 1;
        self.arrive(i);
        id
    }

    pub fn vehicles_calling_at(&self, id: StationId) -> usize {
        self.vehicles
            .iter()
            .filter(|v| v.route.contains(&id))
            .count()
    }

    /// One tick for every vehicle.
    pub(super) fn vehicles_tick(&mut self) {
        for i in 0..self.vehicles.len() {
            let v = &mut self.vehicles[i];
            v.prev = v.pos;
            v.prev_heading = v.heading;
            match v.state {
                State::Loading(0) => {
                    v.next = (v.next + 1) % v.route.len();
                    self.depart(i);
                }
                State::Loading(n) => self.vehicles[i].state = State::Loading(n - 1),
                State::Lost(at) if self.tick >= at => self.depart(i),
                State::Lost(_) => {}
                State::Driving => self.drive(i),
            }
        }
    }

    /// Plans the way to the next stop and sets off (or gets lost).
    fn depart(&mut self, i: usize) {
        let v = &self.vehicles[i];
        let from = self.vehicle_tile(v);
        let target = self.station(v.target()).map(|s| s.tile);
        let path = target.and_then(|to| find_path(self, from, to));
        let v = &mut self.vehicles[i];
        match path {
            Some(path) => {
                v.waypoints = lane_points(&path);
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
        let mut budget = BUS_SPEED;
        loop {
            let v = &self.vehicles[i];
            let Some(&wp) = v.waypoints.first() else {
                self.arrive(i);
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

    /// At a stop: passengers from elsewhere get off and pay; waiting ones get on.
    fn arrive(&mut self, i: usize) {
        if self.vehicles[i].freight.is_some() {
            self.arrive_truck(i);
            return;
        }
        let today = self.day();
        let (owner, sid) = {
            let v = &self.vehicles[i];
            (v.owner, v.target())
        };
        let Some(st) = self.station(sid) else {
            // The stop is gone: skip it.
            let v = &mut self.vehicles[i];
            v.next = (v.next + 1) % v.route.len();
            v.state = State::Loading(0);
            return;
        };
        let (here, accepts) = (st.tile, self.accepts(st));
        let mut income = 0;
        let mut delivered = 0;
        if accepts {
            let tiles: HashMap<StationId, Tile> =
                self.stations.iter().map(|s| (s.id, s.tile)).collect();
            let v = &mut self.vehicles[i];
            v.cargo.retain(|l| {
                if l.from == sid {
                    return true;
                }
                let from = tiles.get(&l.from).copied().unwrap_or(here);
                let dist = from.0.abs_diff(here.0) + from.1.abs_diff(here.1);
                income += fare(dist, today - l.day) * l.count as Money;
                delivered += l.count;
                false
            });
            v.profit_this_year += income;
        }
        let room = {
            let v = &self.vehicles[i];
            v.capacity - v.passengers()
        };
        let st = self.station_mut(sid).expect("exists");
        st.delivered_month += delivered;
        let mut boarded = 0;
        let first_visit = st.owner == owner && st.last_pickup.is_none();
        if st.owner == owner {
            boarded = room.min(st.waiting);
            st.waiting -= boarded;
            st.boarded_month += boarded;
            st.last_pickup = Some(today);
        }
        let town = st.town;
        if let Some(t) = town {
            self.towns[t as usize].boarded_month += boarded;
            // The company's first bus into this town makes the news.
            let before = self.stations.iter().any(|o| {
                o.owner == owner && o.town == Some(t) && o.id != sid && o.last_pickup.is_some()
            });
            if first_visit && !before {
                let text = format!(
                    "FIRST {} BUS ARRIVES IN {}",
                    self.company(owner).name,
                    self.towns[t as usize].name
                );
                self.post(super::news::NewsKind::Town, text, Some(owner), Some(here));
            }
        }
        let v = &mut self.vehicles[i];
        if boarded > 0 {
            match v.cargo.iter_mut().find(|l| l.from == sid && l.day == today) {
                Some(l) => l.count += boarded,
                None => v.cargo.push(Load {
                    from: sid,
                    count: boarded,
                    day: today,
                }),
            }
        }
        v.state = State::Loading(BUS_DWELL);
        if income > 0 {
            self.company_mut(owner).book(Category::Income, income);
            self.events.push(super::Event::Income {
                company: owner,
                tile: here,
                amount: income,
            });
        }
    }

    /// Daily running costs.
    pub(super) fn vehicles_day(&mut self) {
        for i in 0..self.vehicles.len() {
            let owner = self.vehicles[i].owner;
            let daily = match self.vehicles[i].freight {
                Some(_) => TRUCK_RUNNING / 365,
                None => BUS_RUNNING / 365,
            };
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
            });
        }
        let (a, b) = (s.stations[0].id, s.stations[1].id);
        (w, s, a, b)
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
        let pts = lane_points(&l_path((0, 0), (2, 2)));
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
        // 26 tiles at 0.25 a tick is ~104 ticks; give it a few days.
        for _ in 0..24 * 6 {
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
        let mut truck = bus.clone();
        truck.freight = Some(Cargo::Ore);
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
            (bus.speed, bus.dwell, bus.stop),
            (BUS_SPEED, BUS_DWELL, StationKind::Bus)
        );
        let truck = VehicleKind::Truck.spec();
        assert_eq!((truck.name, truck.plural), ("TRUCK", "TRUCKS"));
        assert_eq!(
            (truck.price, truck.running, truck.capacity),
            (TRUCK_PRICE, TRUCK_RUNNING, TRUCK_CAPACITY)
        );
        assert_eq!(
            (truck.speed, truck.dwell, truck.stop),
            (BUS_SPEED, BUS_DWELL, StationKind::Truck)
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
}
