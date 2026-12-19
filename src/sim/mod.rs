//! The simulation: everything that happens in a world, advanced in fixed ticks.
//!
//! Nothing here knows about windows, the GPU or the UI. `Sim::step` moves the
//! world forward by exactly one tick, and the same state plus the same commands
//! always gives the same result.

pub mod authority;
pub mod calendar;
pub mod clock;
pub mod command;
pub mod company;
mod compat;
pub mod difficulty;
pub mod economy;
pub mod freight;
pub mod grid;
mod growth;
pub mod industry;
pub mod news;
pub mod path;
pub mod planner;
pub mod rail;
pub mod report;
mod rival;
pub mod rng;
pub mod roads;
pub mod routes;
pub mod stations;
pub mod tile_use;
pub mod towns;
pub mod vehicles;

pub use calendar::Date;
use company::{Category, Company, CompanyId};
pub use difficulty::Difficulty;
use rng::Rng;
use roads::{Roads, Tile};
use serde::{Deserialize, Serialize};
use stations::{Station, StationId};
use std::sync::atomic::{AtomicU64, Ordering};
use towns::{House, Town};
use vehicles::{Vehicle, VehicleId};

use crate::world::{Scale, World};

static VERSIONS: AtomicU64 = AtomicU64::new(1);

/// A number never handed out before, so renderers can tell any two states apart.
fn first_id() -> u32 {
    1
}

fn next_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

/// A part of the world that is drawn or shown, with its own change counter
/// (`Sim::versions`), so a renderer rebuilds only what changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    /// Road tiles and their links.
    Roads,
    /// Houses and industry.
    Buildings,
    /// Stops.
    Stations,
    /// Routes and the vehicle list: nothing drawn as a structure, but panels
    /// that list them redraw.
    Routes,
    /// Rail track.
    Rail,
}

/// One change counter per `Layer`. Not saved: every state gets fresh numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Versions {
    pub roads: u64,
    pub buildings: u64,
    pub stations: u64,
    pub routes: u64,
    pub rail: u64,
}

impl Default for Versions {
    fn default() -> Self {
        let v = next_version();
        Self {
            roads: v,
            buildings: v,
            stations: v,
            routes: v,
            rail: v,
        }
    }
}

impl Versions {
    fn max(&self) -> u64 {
        self.roads
            .max(self.buildings)
            .max(self.stations)
            .max(self.routes)
            .max(self.rail)
    }
}

/// Something that just happened, for the UI.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A company was paid fares at a stop.
    Income {
        company: CompanyId,
        tile: Tile,
        amount: economy::Money,
    },
}

/// How many of each kind of thing the game holds, for crash reports and
/// performance notes. Read-only: computed from state, never saved.
#[allow(dead_code)] // crash reports and perf notes (ENG-31 consumers)
#[derive(Clone, Copy, Default, Debug)]
pub struct Counts {
    pub vehicles: u32,
    pub stations: u32,
    pub houses: u32,
    /// Road tiles (town and company roads).
    pub roads: u32,
    /// News items kept in the feed.
    pub news: u32,
}

/// One tick is one game hour.
pub const TICKS_PER_DAY: u64 = 24;

/// The whole game state. New feature state goes in its own `Default`
/// sub-struct behind `#[serde(default)]` (like `prices`), so adding it is one
/// line here and none in `Sim::new` (which fills the rest from `Default`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sim {
    /// Ticks since the game began.
    pub tick: u64,
    /// Tiles per side (the world's size).
    pub size: u32,
    /// How big a tile is on the ground (the world's scale).
    #[serde(default = "Scale::legacy")]
    pub scale: Scale,
    /// The player first, then rivals.
    pub companies: Vec<Company>,
    pub roads: Roads,
    pub towns: Vec<Town>,
    pub houses: Vec<House>,
    /// Per tile: index + 1 into `houses`, or 0. Rebuilt on load.
    #[serde(skip)]
    house_grid: Vec<u32>,
    pub stations: Vec<Station>,
    pub next_station_id: StationId,
    #[serde(default)]
    pub vehicles: Vec<Vehicle>,
    #[serde(default = "first_id")]
    pub next_vehicle_id: VehicleId,
    #[serde(default)]
    pub routes: Vec<routes::Route>,
    #[serde(default = "first_id")]
    pub next_route_id: routes::RouteId,
    #[serde(default)]
    pub news: Vec<news::News>,
    #[serde(default)]
    pub industries: Vec<industry::Industry>,
    #[serde(default = "first_id")]
    pub next_industry_id: industry::IndustryId,
    /// Whether industry has been placed (older saves have none yet).
    #[serde(default)]
    pub industries_placed: bool,
    /// Per tile: index + 1 into `industries`, or 0. Rebuilt on load.
    #[serde(skip)]
    industry_grid: Vec<u32>,
    /// Things that just happened, for the UI to show (drained by it; not saved).
    #[serde(skip)]
    pub events: Vec<Event>,
    /// What things cost (the inflation index; base values are game data).
    #[serde(default)]
    pub prices: economy::Prices,
    /// How hard the game is; old saves have none and play as Normal.
    #[serde(default)]
    pub difficulty: Difficulty,
    /// Town councils' ratings of companies.
    #[serde(default)]
    pub authority: authority::Authority,
    /// Rail track (older saves have none).
    #[serde(default)]
    pub rail: rail::RailState,
    rng: Rng,
    /// Changes whenever any layer changes: the largest of `versions`. Not
    /// saved: every state gets a fresh number.
    #[serde(skip, default = "next_version")]
    pub version: u64,
    /// Per-layer change counters, for rebuilding only what changed.
    #[serde(skip)]
    pub versions: Versions,
}

impl Sim {
    /// How many vehicles, stations, houses, road tiles and news items there are.
    #[allow(dead_code)] // crash reports and perf notes (ENG-31 consumers)
    pub fn counts(&self) -> Counts {
        let n = |len: usize| u32::try_from(len).unwrap_or(u32::MAX);
        Counts {
            vehicles: n(self.vehicles.len()),
            stations: n(self.stations.len()),
            houses: n(self.houses.len()),
            roads: n(self.roads.tiles().count()),
            news: n(self.news.len()),
        }
    }

    /// A new game: the player's company plus `rivals` AI companies.
    pub fn new(world: &World, rivals: usize) -> Self {
        Self::new_with(world, rivals, Difficulty::default())
    }

    /// A new game at the given difficulty (it sets the starting cash).
    pub fn new_with(world: &World, rivals: usize, difficulty: Difficulty) -> Self {
        let companies = (0..=rivals)
            .map(|i| {
                let mut c = Company::new(i as CompanyId, i > 0);
                c.money = difficulty.rules().start_cash;
                c
            })
            .collect();
        let cells = (world.size * world.size) as usize;
        let mut sim = Self {
            size: world.size,
            scale: world.scale(),
            companies,
            difficulty,
            roads: Roads::new(world.size),
            house_grid: vec![0; cells],
            next_station_id: 1,
            next_vehicle_id: 1,
            next_route_id: 1,
            next_industry_id: 1,
            industry_grid: vec![0; cells],
            rng: Rng::new(world.seed),
            ..Self::default()
        };
        sim.version = sim.versions.max();
        sim.generate_towns(world);
        sim.generate_industries(world);
        sim
    }

    /// Restores what is not saved; call after deserializing.
    pub fn after_load(&mut self) {
        self.version = self.versions.max();
        self.rebuild_house_grid();
        self.rebuild_industry_grid();
        self.recount_population();
        self.adopt_buildings();
        self.adopt_kinds();
        self.adopt_routes();
    }

    fn idx(&self, t: Tile) -> usize {
        (t.1 * self.size + t.0) as usize
    }

    /// Manhattan distance between two tiles in whole metres, for money maths.
    pub fn distance_m(&self, a: Tile, b: Tile) -> u32 {
        let tiles = a.0.abs_diff(b.0) + a.1.abs_diff(b.1);
        self.scale.metres(tiles as f32).round() as u32
    }

    /// How many tiles a stop's catchment reaches in each direction.
    pub fn catchment_reach(&self) -> i64 {
        self.scale.tiles(economy::CATCHMENT_M).round() as i64
    }

    /// Marks one layer as changed.
    pub fn changed_layer(&mut self, layer: Layer) {
        let v = next_version();
        match layer {
            Layer::Roads => self.versions.roads = v,
            Layer::Buildings => self.versions.buildings = v,
            Layer::Stations => self.versions.stations = v,
            Layer::Routes => self.versions.routes = v,
            Layer::Rail => self.versions.rail = v,
        }
        self.version = v;
    }

    /// Whole days since the game began.
    pub fn day(&self) -> u64 {
        self.tick / TICKS_PER_DAY
    }

    pub fn date(&self) -> Date {
        Date::from_day(self.day())
    }

    pub fn company(&self, id: CompanyId) -> &Company {
        &self.companies[id as usize]
    }

    pub fn company_mut(&mut self, id: CompanyId) -> &mut Company {
        &mut self.companies[id as usize]
    }

    /// Makes sure company `id` exists (adding rivals up to it) and returns it.
    pub fn ensure_company(&mut self, id: CompanyId) -> &mut Company {
        while self.companies.len() <= id as usize {
            let next = self.companies.len() as CompanyId;
            let mut c = Company::new(next, true);
            c.money = self.difficulty.rules().start_cash;
            self.companies.push(c);
        }
        &mut self.companies[id as usize]
    }

    /// Advances the world by one tick.
    pub fn step(&mut self, world: &World) {
        self.tick += 1;
        self.vehicles_tick(world);
        if self.tick.is_multiple_of(TICKS_PER_DAY) {
            self.new_day(world);
        }
    }

    fn new_day(&mut self, world: &World) {
        self.industry_day();
        self.station_day();
        self.spoil_cargo();
        self.vehicles_day();
        self.rivals_day(world);
        let date = self.date();
        if date.day == 1 {
            self.end_month();
            self.grow_towns(world);
            self.authority_month();
            if date.month == 1 {
                self.end_year();
            }
        }
    }

    fn end_month(&mut self) {
        self.station_month();
        self.industry_month();
        let (road_upkeep, stop_upkeep) = (
            self.price(economy::Price::RoadUpkeep),
            self.price(economy::Price::StopUpkeep),
        );
        for i in 0..self.companies.len() {
            let id = i as CompanyId;
            let roads = self.roads.count_owned(id) as i64;
            let stops = self.stations.iter().filter(|s| s.owner == id).count() as i64;
            let upkeep = (roads * road_upkeep + stops * stop_upkeep + self.track_upkeep(id)) / 12;
            if upkeep > 0 {
                self.companies[i].book(Category::Property, -upkeep);
            }
        }
        for c in &mut self.companies {
            c.ledger.end_month();
        }
        self.drift_opinion();
        self.check_solvency();
    }

    /// Public opinion creeps back by a point a month, a little higher for
    /// companies that run buses.
    fn drift_opinion(&mut self) {
        for i in 0..self.companies.len() {
            let id = self.companies[i].id;
            let serving = self.vehicles.iter().any(|v| v.owner == id);
            let target = if serving {
                economy::OPINION_SERVING
            } else {
                economy::OPINION_START
            };
            let c = &mut self.companies[i];
            if c.opinion < target {
                c.opinion += 1;
            }
        }
    }

    /// A company in the red at enough month-ends running (the difficulty says how many) goes bankrupt: its buses
    /// are sold for scrap and its stops closed. Rivals then drop out; the player
    /// can only watch.
    fn check_solvency(&mut self) {
        for i in 0..self.companies.len() {
            let c = &mut self.companies[i];
            if c.bankrupt {
                continue;
            }
            if c.money >= 0 {
                c.red_months = 0;
                continue;
            }
            c.red_months += 1;
            let (id, name, months) = (c.id, c.name.clone(), c.red_months);
            let limit = self.difficulty.rules().bankrupt_months;
            if months >= limit {
                self.companies[i].bankrupt = true;
                let ids: Vec<_> = self
                    .vehicles
                    .iter()
                    .filter(|v| v.owner == id)
                    .map(|v| v.id)
                    .collect();
                for v in ids {
                    self.release_train(v);
                }
                self.vehicles.retain(|v| v.owner != id);
                self.stations.retain(|s| s.owner != id);
                self.routes.retain(|r| r.owner != id);
                self.changed_layer(Layer::Stations);
                self.changed_layer(Layer::Routes);
                self.post(
                    news::NewsKind::Warning,
                    format!("{name} HAS GONE BANKRUPT"),
                    Some(id),
                    None,
                );
            } else {
                let left = limit - months;
                let text = format!(
                    "{name} IS IN THE RED. {left} MONTH{} TO PAY OFF THE DEBT",
                    if left == 1 { "" } else { "S" }
                );
                self.post(news::NewsKind::Warning, text, Some(id), None);
            }
        }
    }

    fn end_year(&mut self) {
        self.inflate_year();
        self.vehicles_year();
        for c in &mut self.companies {
            c.ledger.end_year();
        }
        let year = self.date().year - 1;
        let reports: Vec<_> = self
            .companies
            .iter()
            .filter(|c| !c.bankrupt)
            .map(|c| {
                let profit: economy::Money = c.ledger.last_year.iter().sum();
                let verb = if profit >= 0 { "MADE" } else { "LOST" };
                let text = format!(
                    "{year}: {} {verb} {}",
                    c.name,
                    economy::fmt_money(profit.abs())
                );
                (c.id, text)
            })
            .collect();
        for (id, text) in reports {
            self.post(news::NewsKind::Report, text, Some(id), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_match_the_collections() {
        let w = World::flat(1, 1, 0);
        let mut sim = Sim::new(&w, 1);
        let rng_before = format!("{:?}", sim.rng);
        let c = sim.counts();
        assert_eq!(c.vehicles as usize, sim.vehicles.len());
        assert_eq!(c.stations as usize, sim.stations.len());
        assert_eq!(c.houses as usize, sim.houses.len());
        assert_eq!(c.news as usize, sim.news.len());
        assert_eq!(c.roads as usize, sim.roads.tiles().count());
        // Reading counts draws no randomness.
        assert_eq!(format!("{:?}", sim.rng), rng_before);
        let free: Vec<Tile> = (0..sim.size)
            .flat_map(|y| (0..sim.size).map(move |x| (x, y)))
            .filter(|&t| !sim.roads.has(t))
            .take(2)
            .collect();
        for &t in &free {
            sim.roads.place(t, roads::Owner::Town);
        }
        assert_eq!(sim.counts().roads, c.roads + 2);
    }

    #[test]
    fn month_and_year_ends_roll_the_books() {
        let w = World::flat(1, 1, 0);
        let mut sim = Sim::new(&w, 1);
        assert_eq!(sim.companies.len(), 2);
        assert!(!sim.companies[0].ai && sim.companies[1].ai);
        sim.company_mut(0)
            .book(company::Category::Construction, -1000);
        for _ in 0..31 * TICKS_PER_DAY {
            sim.step(&w);
        }
        assert_eq!(sim.date().month, 2);
        assert_eq!(sim.company(0).ledger.months, vec![-1000]);
        for _ in 0..334 * TICKS_PER_DAY {
            sim.step(&w);
        }
        assert_eq!(sim.date().year, 1951);
        assert_eq!(sim.company(0).ledger.last_year[3], -1000);
    }

    #[test]
    fn months_in_the_red_make_bankruptcy() {
        let w = World::flat(1, 1, 0);
        let mut sim = Sim::new(&w, 1);
        sim.company_mut(1).money = -5;
        let months = sim.difficulty.rules().bankrupt_months as u64;
        for _ in 0..(months * 31 + 1) * TICKS_PER_DAY {
            sim.step(&w);
        }
        assert!(sim.company(1).bankrupt);
        assert!(!sim.company(0).bankrupt);
        assert!(
            sim.news
                .iter()
                .any(|n| n.text.ends_with("HAS GONE BANKRUPT"))
        );
        let r = sim.quote(&w, 1, &command::Command::BuildStation { tile: (1, 1) });
        assert_eq!(r.unwrap_err().reason, "BANKRUPT");
    }
}
