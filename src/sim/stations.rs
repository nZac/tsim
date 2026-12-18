//! Bus stops: where passengers wait. A stop gathers passengers from the houses
//! within its catchment each day, more when it is served often; when stops of
//! different companies cover the same houses, the better-rated one gets more.

use super::Sim;
use super::command::Refusal;
use super::company::CompanyId;
use super::economy::{Money, Price};
use super::industry::{Cargo, Industry};
use super::rail::{Dir8, TrackKind};
use super::roads::{Dir, Tile};
use super::towns::TownId;
use super::vehicles::Carries;
use crate::world::World;
use serde::{Deserialize, Serialize};

pub type StationId = u32;

/// What a stop is for: passengers (buses), cargo (trucks), or both (rail
/// stations, whose platforms are runs of track tiles; see `Platform`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StationKind {
    #[default]
    Bus,
    Truck,
    Rail,
}

impl StationKind {
    /// "BUS STOPS": for messages.
    pub fn plural(self) -> &'static str {
        match self {
            StationKind::Bus => "BUS STOPS",
            StationKind::Truck => "TRUCK STOPS",
            StationKind::Rail => "RAIL STATIONS",
        }
    }

    /// Whether houses in its catchment send passengers to it.
    pub fn gathers_passengers(self) -> bool {
        matches!(self, StationKind::Bus | StationKind::Rail)
    }

    /// Whether industries in its catchment send cargo to it.
    pub fn gathers_cargo(self) -> bool {
        matches!(self, StationKind::Truck | StationKind::Rail)
    }
}

/// Most platforms (parallel runs) one rail station can have.
pub const MAX_PLATFORMS: usize = 8;
/// Shortest and longest platform, in metres (a run is whole tiles).
pub const MIN_PLATFORM_M: f32 = 12.0;
pub const MAX_PLATFORM_M: f32 = 400.0;
/// How far apart the lines of one station's platforms may be, in metres.
pub const MAX_SPREAD_M: f32 = 24.0;

/// One platform of a rail station: a run of plain straight track tiles in a
/// line, `len` tiles from `start` towards `dir` (`Dir8::E` or `Dir8::S`,
/// the positive way, so `start` is the west or north end).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Platform {
    pub start: Tile,
    pub dir: Dir8,
    pub len: u32,
}

impl Platform {
    /// A run along a line from `a` to `b` (either end first), if they share a
    /// row or column and differ.
    pub fn between(a: Tile, b: Tile) -> Option<Platform> {
        if a == b {
            return None;
        }
        if a.1 == b.1 {
            Some(Platform {
                start: (a.0.min(b.0), a.1),
                dir: Dir8::E,
                len: a.0.abs_diff(b.0) + 1,
            })
        } else if a.0 == b.0 {
            Some(Platform {
                start: (a.0, a.1.min(b.1)),
                dir: Dir8::S,
                len: a.1.abs_diff(b.1) + 1,
            })
        } else {
            None
        }
    }

    /// The tile `i` along the run (0 is `start`).
    pub fn tile(&self, i: u32) -> Tile {
        match self.dir {
            Dir8::E => (self.start.0 + i, self.start.1),
            _ => (self.start.0, self.start.1 + i),
        }
    }

    /// Its tiles, from `start`.
    pub fn tiles(&self) -> impl Iterator<Item = Tile> + use<> {
        let p = *self;
        (0..p.len).map(move |i| p.tile(i))
    }

    /// The far end from `start`.
    pub fn end(&self) -> Tile {
        self.tile(self.len - 1)
    }

    pub fn contains(&self, t: Tile) -> bool {
        match self.dir {
            Dir8::E => t.1 == self.start.1 && t.0 >= self.start.0 && t.0 - self.start.0 < self.len,
            _ => t.0 == self.start.0 && t.1 >= self.start.1 && t.1 - self.start.1 < self.len,
        }
    }

    /// The run's two headings: along `dir`, and back.
    pub fn headings(&self) -> [Dir8; 2] {
        [self.dir, self.dir.opposite()]
    }

    /// Where the front of a train heading `heading` along the platform
    /// stops: the far end in that direction. `None` if the platform doesn't
    /// run that way.
    pub fn stop_tile(&self, heading: Dir8) -> Option<Tile> {
        if heading == self.dir {
            Some(self.end())
        } else if heading == self.dir.opposite() {
            Some(self.start)
        } else {
            None
        }
    }

    /// The tile line across the run (z for an east-west run, x for a
    /// north-south one).
    fn line(&self) -> u32 {
        match self.dir {
            Dir8::E => self.start.1,
            _ => self.start.0,
        }
    }

    /// The span along the run, inclusive.
    fn span(&self) -> (u32, u32) {
        let a = match self.dir {
            Dir8::E => self.start.0,
            _ => self.start.1,
        };
        (a, a + self.len - 1)
    }

    /// Whether `t` is within `r` tiles of any tile of the run (a rectangle).
    fn near(&self, t: Tile, r: i64) -> bool {
        let (a, b) = self.span();
        let (along, across) = match self.dir {
            Dir8::E => (t.0 as i64, t.1 as i64),
            _ => (t.1 as i64, t.0 as i64),
        };
        along >= a as i64 - r && along <= b as i64 + r && (across - self.line() as i64).abs() <= r
    }
}

/// Where a train of some length can stop at a platform: the node a train
/// searches for (`TrackGraph` node: tile and heading) and the tiles it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformStop {
    /// Index into `Station::platforms`.
    pub platform: usize,
    /// Front of the train: the tile it stops on and the way it faces.
    pub node: (Tile, Dir8),
    /// Tiles the train stands on, front first.
    pub tiles: Vec<Tile>,
}

/// A run asked for in `Command::BuildRailStation`: both end tiles, inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformSpec {
    pub from: Tile,
    pub to: Tile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Station {
    pub id: StationId,
    pub owner: CompanyId,
    pub tile: Tile,
    pub name: String,
    /// The town it was built in (or nearest to).
    pub town: Option<TownId>,
    /// Passengers waiting to board.
    pub waiting: u32,
    /// 0..=100: how well served the stop is; drives how many passengers come.
    pub rating: u8,
    /// The day a bus last called to pick up, if ever.
    pub last_pickup: Option<u64>,
    /// Passengers who boarded / got off here, this month and last.
    pub boarded_month: u32,
    pub boarded_last_month: u32,
    pub delivered_month: u32,
    pub delivered_last_month: u32,
    #[serde(default)]
    pub kind: StationKind,
    /// Truck stops: tonnes of each cargo waiting (by `Cargo::index`). Saves
    /// with fewer cargoes load padded.
    #[serde(default, deserialize_with = "super::compat::pad")]
    pub cargo: [u32; Cargo::COUNT],
    /// Rail stations: the platforms. Its `tile` is a tile of the first.
    #[serde(default)]
    pub platforms: Vec<Platform>,
}

impl Station {
    /// Whether it is a rail station (platforms on track tiles).
    pub fn is_rail(&self) -> bool {
        self.kind == StationKind::Rail
    }

    /// Every tile it stands on: its platform tiles, or just `tile`.
    #[allow(dead_code)] // rail-ui
    pub fn tiles(&self) -> Vec<Tile> {
        if self.platforms.is_empty() {
            vec![self.tile]
        } else {
            self.platforms.iter().flat_map(|p| p.tiles()).collect()
        }
    }

    /// Passengers, or tonnes of cargo, waiting.
    pub fn waiting_total(&self) -> u32 {
        let mut n = 0;
        if self.kind.gathers_passengers() {
            n += self.waiting;
        }
        if self.kind.gathers_cargo() {
            n += self.cargo.iter().sum::<u32>();
        }
        n
    }

    /// Takes up to `room` of `what` from those waiting, if this kind of stop
    /// gathers it; returns how many.
    pub fn take(&mut self, what: Carries, room: u32) -> Option<u32> {
        let pile = match what {
            Carries::Passengers if self.kind.gathers_passengers() => &mut self.waiting,
            Carries::Cargo(c) if self.kind.gathers_cargo() => &mut self.cargo[c.index()],
            _ => return None,
        };
        let n = room.min(*pile);
        *pile -= n;
        Some(n)
    }
}

/// Rating a new stop starts with.
pub const START_RATING: u8 = 60;
/// Passengers a house of population `p` makes per day at full rating, as `p / this`.
pub const PEOPLE_PER_DAILY_PASSENGER: f32 = 50.0;
/// Waiting passengers beyond this start to give up and leave.
pub const PATIENCE: u32 = 120;
/// A stop accepts arriving passengers only if it covers at least this many people.
pub const MIN_ACCEPT_POPULATION: u32 = 10;

const SUFFIXES: [&str; 9] = [
    "CENTRAL", "NORTH", "EAST", "SOUTH", "WEST", "MARKET", "PARK", "CROSS", "HIGH ST",
];

/// Whether a stop may go on a road tile with these links: straight or a dead end.
pub fn straight(links: u8) -> bool {
    let ns = Dir::N.bit() | Dir::S.bit();
    let ew = Dir::E.bit() | Dir::W.bit();
    links != 0 && (links & !ns == 0 || links & !ew == 0)
}

impl Sim {
    pub fn station(&self, id: StationId) -> Option<&Station> {
        self.stations.iter().find(|s| s.id == id)
    }

    pub fn station_mut(&mut self, id: StationId) -> Option<&mut Station> {
        self.stations.iter_mut().find(|s| s.id == id)
    }

    /// The stop on tile `t`: a road stop's tile, or any tile of a rail
    /// station's platforms.
    pub fn station_at(&self, t: Tile) -> Option<&Station> {
        self.stations
            .iter()
            .find(|s| s.tile == t || s.platforms.iter().any(|p| p.contains(t)))
    }

    /// Tiles a stop on `t` gathers passengers from.
    pub fn catchment(&self, t: Tile) -> impl Iterator<Item = Tile> + use<> {
        let size = self.size as i64;
        let (cx, cz) = (t.0 as i64, t.1 as i64);
        let r = self.catchment_reach();
        (-r..=r).flat_map(move |dz| {
            (-r..=r).filter_map(move |dx| {
                let (x, z) = (cx + dx, cz + dz);
                (x >= 0 && z >= 0 && x < size && z < size).then_some((x as u32, z as u32))
            })
        })
    }

    /// People living or working within reach of a stop on `t` (of the whole
    /// station, if a rail station stands there).
    pub fn catchment_population(&self, t: Tile) -> u32 {
        match self.station_at(t) {
            Some(s) if s.is_rail() => self.station_population(s),
            _ => self.plain_population(t),
        }
    }

    fn plain_population(&self, t: Tile) -> u32 {
        self.catchment(t)
            .filter_map(|c| self.house_at(c))
            .map(|h| h.people())
            .sum()
    }

    /// People within reach of a stop, over all its platforms.
    pub fn station_population(&self, s: &Station) -> u32 {
        if !s.is_rail() {
            return self.plain_population(s.tile);
        }
        self.houses
            .iter()
            .filter(|h| self.station_covers(s, h.tile))
            .map(|h| h.people())
            .sum()
    }

    /// Whether passengers can get off at a stop (it is near enough people).
    pub fn accepts(&self, s: &Station) -> bool {
        self.station_population(s) >= MIN_ACCEPT_POPULATION
    }

    /// Whether a stop takes deliveries of `what`: passengers if it is near
    /// enough people, cargo if an industry it reaches takes it.
    pub fn station_accepts(&self, s: &Station, what: Carries) -> bool {
        match what {
            Carries::Passengers => self.accepts(s),
            Carries::Cargo(c) => self
                .industries
                .iter()
                .any(|i| i.kind.accepts().contains(&c) && self.station_reaches(s, i)),
        }
    }

    /// Whether tile `t` is in a stop's catchment. Every catchment test goes
    /// through here (or `station_reaches`), so a stop that covers more than
    /// one tile changes only these two.
    pub fn station_covers(&self, s: &Station, t: Tile) -> bool {
        let r = self.catchment_reach();
        if !s.platforms.is_empty() {
            return s.platforms.iter().any(|p| p.near(t, r));
        }
        (s.tile.0 as i64 - t.0 as i64).abs() <= r && (s.tile.1 as i64 - t.1 as i64).abs() <= r
    }

    /// Whether any tile of an industry is in a stop's catchment.
    pub fn station_reaches(&self, s: &Station, ind: &Industry) -> bool {
        let r = self.catchment_reach();
        if s.platforms.is_empty() {
            return ind.near(s.tile, r);
        }
        s.platforms
            .iter()
            .any(|p| p.tiles().any(|t| ind.near(t, r)))
    }

    /// A name for a new stop: its town and which part of town it is in.
    pub(super) fn station_name(&self, t: Tile) -> (Option<TownId>, String) {
        let Some((id, d)) = self.nearest_town(t) else {
            return (None, format!("STOP {}", self.next_station_id));
        };
        let town = &self.towns[id as usize];
        let (dx, dz) = (
            t.0 as f32 - town.center.0 as f32,
            t.1 as f32 - town.center.1 as f32,
        );
        let first = if d <= 1.5 {
            0
        } else if dz.abs() >= dx.abs() {
            if dz < 0.0 { 1 } else { 3 }
        } else if dx > 0.0 {
            2
        } else {
            4
        };
        let base = &town.name;
        let taken = |n: &str| self.stations.iter().any(|s| s.name == n);
        for k in 0..SUFFIXES.len() {
            let name = format!("{base} {}", SUFFIXES[(first + k) % SUFFIXES.len()]);
            if !taken(&name) {
                return (Some(id), name);
            }
        }
        (Some(id), format!("{base} {}", self.next_station_id))
    }

    /// `Command::BuildStation` / `BuildTruckStop`: a stop of `kind` on a
    /// straight road tile with no stop yet.
    pub(super) fn quote_build_stop(
        &self,
        world: &World,
        kind: StationKind,
        t: Tile,
    ) -> Result<Money, Refusal> {
        if !world.contains(t.0 as i64, t.1 as i64) {
            return Err(Refusal::at("OUTSIDE THE WORLD", t));
        }
        if !self.roads.has(t) {
            return Err(Refusal::at("STOPS GO ON ROADS", t));
        }
        if self.station_at(t).is_some() {
            return Err(Refusal::at("ALREADY A STOP HERE", t));
        }
        if self.rail.has(t) && self.rail.kind(t) != Some(TrackKind::Tram) {
            return Err(Refusal::at("TRACK IN THE WAY", t));
        }
        if !straight(self.roads.links(t)) {
            return Err(Refusal::at("NEEDS A STRAIGHT ROAD", t));
        }
        Ok(self.price(Price::Stop(kind)))
    }

    pub(super) fn apply_build_stop(&mut self, company: CompanyId, kind: StationKind, tile: Tile) {
        let (town, mut name) = self.station_name(tile);
        if kind.gathers_cargo() {
            name = self.truck_stop_name(tile);
        }
        let id = self.next_station_id;
        self.next_station_id += 1;
        self.stations.push(Station {
            id,
            owner: company,
            tile,
            name,
            town,
            waiting: 0,
            rating: START_RATING,
            last_pickup: None,
            boarded_month: 0,
            boarded_last_month: 0,
            delivered_month: 0,
            delivered_last_month: 0,
            kind,
            cargo: [0; Cargo::COUNT],
            platforms: Vec::new(),
        });
    }

    /// `Command::RemoveStation`: one of the company's stops no vehicle calls at.
    pub(super) fn quote_remove_stop(
        &self,
        company: CompanyId,
        station: StationId,
    ) -> Result<Money, Refusal> {
        match self.station(station) {
            Some(s) if s.owner == company => {
                if self.vehicles_calling_at(station) > 0 {
                    return Err(Refusal::at("VEHICLES STILL CALL HERE", s.tile));
                }
                let platform_tiles: Money = s.platforms.iter().map(|p| p.len as Money).sum();
                let per_tile = match self.station_track(station) {
                    Some(TrackKind::Monorail) => Price::MonoPlatformRemove,
                    _ => Price::RailPlatformRemove,
                };
                Ok(self.price(Price::StopRemove) + platform_tiles * self.price(per_tile))
            }
            Some(s) => Err(Refusal::at("NOT YOUR STOP", s.tile)),
            None => Err(Refusal::new("NO SUCH STOP")),
        }
    }

    pub(super) fn apply_remove_stop(&mut self, station: StationId) {
        self.stations.retain(|s| s.id != station);
        self.drop_stop_from_routes(station);
    }

    /// Daily: passengers arrive at served stops, impatient ones leave, ratings move.
    pub(super) fn station_day(&mut self) {
        let today = self.day();
        let served = self.served_stations();
        // Each house's daily passengers are shared among the served stops that
        // reach it, in proportion to their ratings.
        let mut gained = vec![0f32; self.stations.len()];
        let mut covering: Vec<(usize, f32)> = Vec::new();
        let riders: Vec<f32> = self
            .companies
            .iter()
            .map(|c| super::economy::ridership(c.opinion))
            .collect();
        for h in &self.houses {
            covering.clear();
            for (i, s) in self.stations.iter().enumerate() {
                if s.kind.gathers_passengers()
                    && served.contains(&s.id)
                    && self.station_covers(s, h.tile)
                {
                    covering.push((i, s.rating as f32 / 100.0));
                }
            }
            if covering.is_empty() {
                continue;
            }
            let best = covering.iter().map(|c| c.1).fold(0.0, f32::max);
            let total: f32 = covering.iter().map(|c| c.1).sum::<f32>().max(1e-3);
            // Residents and workers both travel (jobs are destinations too).
            let made = h.people() as f32 / PEOPLE_PER_DAILY_PASSENGER * best;
            for &(i, r) in &covering {
                let owner = self.stations[i].owner as usize;
                gained[i] += made * r / total * riders.get(owner).copied().unwrap_or(1.0);
            }
        }
        for (i, s) in self.stations.iter_mut().enumerate() {
            let g = gained[i];
            let whole = g.floor() as u32 + self.rng.chance(g.fract()) as u32;
            s.waiting += whole;
            if s.waiting > PATIENCE {
                s.waiting -= (s.waiting - PATIENCE).div_ceil(10);
            }
            // Rating drifts toward a target set by how recently a bus called and
            // how many are left waiting.
            let since = s.last_pickup.map(|d| today.saturating_sub(d));
            let mut target: i32 = 30;
            target += match since {
                Some(0..=3) => 40,
                Some(4..=7) => 30,
                Some(8..=15) => 15,
                Some(16..=30) => 5,
                _ => 0,
            };
            target += match s.waiting_total() {
                0..50 => 20,
                50..100 => 10,
                100..200 => 0,
                _ => -15,
            };
            let r = s.rating as i32;
            s.rating = (r + (target - r).clamp(-2, 2)).clamp(0, 100) as u8;
        }
    }

    /// Stops that at least one bus calls at.
    pub fn served_stations(&self) -> Vec<StationId> {
        let mut out: Vec<StationId> = self
            .vehicles
            .iter()
            .flat_map(|v| v.route.iter().copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub(super) fn station_month(&mut self) {
        for s in &mut self.stations {
            s.boarded_last_month = std::mem::take(&mut s.boarded_month);
            s.delivered_last_month = std::mem::take(&mut s.delivered_month);
        }
        for t in &mut self.towns {
            t.boarded_last_month = std::mem::take(&mut t.boarded_month);
            t.supplied_last_month = std::mem::take(&mut t.supplied_month);
        }
    }
}

impl Sim {
    /// The rail station with a platform on tile `t`.
    pub fn rail_station_at(&self, t: Tile) -> Option<&Station> {
        self.stations
            .iter()
            .find(|s| s.platforms.iter().any(|p| p.contains(t)))
    }

    /// Which station and platform (index into `Station::platforms`) tile `t`
    /// belongs to.
    pub fn platform_at(&self, t: Tile) -> Option<(StationId, usize)> {
        self.stations.iter().find_map(|s| {
            s.platforms
                .iter()
                .position(|p| p.contains(t))
                .map(|i| (s.id, i))
        })
    }

    /// The station tile that track work on `t` would disturb: `t` itself if
    /// it is a platform tile, or a platform tile `t` links to (taking `t` up
    /// would cut its link). Stations are locked against track edits.
    pub fn station_lock_near(&self, t: Tile) -> Option<Tile> {
        if self.rail_station_at(t).is_some() {
            return Some(t);
        }
        Dir8::in_bits(self.rail.links(t))
            .filter_map(|d| super::rail::step8(t, d, self.size))
            .find(|&n| self.rail_station_at(n).is_some())
    }

    /// The tiles of `runs` as platforms for `company`, checked against the
    /// track, with `existing` the platforms the station already has.
    fn plan_platforms(
        &self,
        world: &World,
        company: CompanyId,
        runs: &[PlatformSpec],
        existing: &[Platform],
    ) -> Result<Vec<Platform>, Refusal> {
        if runs.is_empty() {
            return Err(Refusal::new("A STATION NEEDS A PLATFORM"));
        }
        if runs.len() + existing.len() > MAX_PLATFORMS {
            return Err(Refusal::new("TOO MANY PLATFORMS"));
        }
        let min = self.scale.tiles(MIN_PLATFORM_M).ceil().max(2.0) as u32;
        let max = self.scale.tiles(MAX_PLATFORM_M).floor().max(2.0) as u32;
        let spread = self.scale.tiles(MAX_SPREAD_M).floor().max(1.0) as u32;
        let mut all: Vec<Platform> = existing.to_vec();
        let mut new = Vec::with_capacity(runs.len());
        for r in runs {
            let p = Platform::between(r.from, r.to)
                .ok_or_else(|| Refusal::at("PLATFORMS RUN IN STRAIGHT LINES", r.to))?;
            if p.len < min {
                return Err(Refusal::at("PLATFORM TOO SHORT", r.to));
            }
            if p.len > max {
                return Err(Refusal::at("PLATFORM TOO LONG", r.to));
            }
            let want = if p.dir == Dir8::E { Dir8::E } else { Dir8::N };
            for t in p.tiles() {
                if !world.contains(t.0 as i64, t.1 as i64) {
                    return Err(Refusal::at("OUTSIDE THE WORLD", t));
                }
                let Some(k) = self.rail.get(t) else {
                    return Err(Refusal::at("PLATFORMS GO ON YOUR OWN TRACK", t));
                };
                if k.owner != company {
                    let name = &self.company(k.owner).name;
                    return Err(Refusal::at(format!("OWNED BY {name}"), t));
                }
                if !matches!(k.kind, TrackKind::Heavy | TrackKind::Monorail) {
                    return Err(Refusal::at("PLATFORMS GO ON RAIL", t));
                }
                // One station is all one kind of track.
                let first = existing
                    .first()
                    .map(|p| p.start)
                    .or_else(|| runs.first().map(|r| r.from))
                    .and_then(|t| self.rail.get(t))
                    .map(|f| f.kind);
                if first.is_some_and(|f| f != k.kind) {
                    return Err(Refusal::at("A STATION IS ALL RAIL OR ALL MONORAIL", t));
                }
                if self.roads.has(t) {
                    return Err(Refusal::at("NO STATIONS ON LEVEL CROSSINGS", t));
                }
                if self.rail.straight(t) != Some(want) {
                    return Err(Refusal::at("PLATFORMS NEED PLAIN STRAIGHT TRACK", t));
                }
                if self.rail_station_at(t).is_some() || new.iter().any(|o: &Platform| o.contains(t))
                {
                    return Err(Refusal::at("ALREADY A STATION HERE", t));
                }
            }
            new.push(p);
        }
        all.extend(&new);
        let first = all[0];
        for p in &all {
            if p.dir != first.dir {
                return Err(Refusal::at("PLATFORMS MUST BE PARALLEL", p.start));
            }
            if p.line().abs_diff(first.line()) > spread {
                return Err(Refusal::at("PLATFORMS TOO FAR APART", p.start));
            }
            let ((a0, a1), (b0, b1)) = (p.span(), first.span());
            if a1 < b0 || b1 < a0 {
                return Err(Refusal::at(
                    "PLATFORMS MUST OVERLAP ALONG THE LINE",
                    p.start,
                ));
            }
        }
        Ok(new)
    }

    /// `Command::BuildRailStation`: a new station with these platforms, or
    /// more platforms for the company's `station`.
    pub(super) fn quote_build_rail_station(
        &self,
        world: &World,
        company: CompanyId,
        runs: &[PlatformSpec],
        station: Option<StationId>,
    ) -> Result<Money, Refusal> {
        let existing = match station {
            Some(id) => match self.station(id) {
                Some(s) if s.owner != company => {
                    return Err(Refusal::at("NOT YOUR STATION", s.tile));
                }
                Some(s) if !s.is_rail() => return Err(Refusal::at("NOT A RAIL STATION", s.tile)),
                Some(s) => s.platforms.clone(),
                None => return Err(Refusal::new("NO SUCH STATION")),
            },
            None => Vec::new(),
        };
        let new = self.plan_platforms(world, company, runs, &existing)?;
        let tiles: Money = new.iter().map(|p| p.len as Money).sum();
        let mono = self.rail.get(new[0].start).map(|k| k.kind) == Some(TrackKind::Monorail);
        let (stop, platform) = if mono {
            (Price::MonoStation, Price::MonoPlatform)
        } else {
            (Price::Stop(StationKind::Rail), Price::RailPlatform)
        };
        let building = if station.is_none() {
            self.price(stop)
        } else {
            0
        };
        Ok(building + tiles * self.price(platform))
    }

    pub(super) fn apply_build_rail_station(
        &mut self,
        world: &World,
        company: CompanyId,
        runs: &[PlatformSpec],
        station: Option<StationId>,
    ) {
        let existing = station
            .and_then(|id| self.station(id))
            .map(|s| s.platforms.clone())
            .unwrap_or_default();
        let new = self
            .plan_platforms(world, company, runs, &existing)
            .expect("quoted");
        if let Some(s) = station.and_then(|id| self.station_mut(id)) {
            s.platforms.extend(new);
            return;
        }
        let anchor = new[0].tile(new[0].len / 2);
        let (town, name) = self.station_name(anchor);
        let name = format!("{name} STATION");
        let name = if self.stations.iter().any(|s| s.name == name) {
            format!("{name} {}", self.next_station_id)
        } else {
            name
        };
        let id = self.next_station_id;
        self.next_station_id += 1;
        self.stations.push(Station {
            id,
            owner: company,
            tile: anchor,
            name,
            town,
            waiting: 0,
            rating: START_RATING,
            last_pickup: None,
            boarded_month: 0,
            boarded_last_month: 0,
            delivered_month: 0,
            delivered_last_month: 0,
            kind: StationKind::Rail,
            cargo: [0; Cargo::COUNT],
            platforms: new,
        });
    }

    /// Where a train `length_m` metres long can stop at rail station `id`:
    /// each platform at least that long, in each direction. The front stops
    /// at the platform's far end for its heading; trains search for `node`
    /// on the `TrackGraph`, and `tiles` are the tiles it then covers.
    pub fn platform_stops(&self, id: StationId, length_m: f32) -> Vec<PlatformStop> {
        let Some(s) = self.station(id).filter(|s| s.is_rail()) else {
            return Vec::new();
        };
        let need = self.scale.tiles(length_m).ceil().max(1.0) as u32;
        let mut out = Vec::new();
        for (i, p) in s.platforms.iter().enumerate() {
            if p.len < need {
                continue;
            }
            for heading in p.headings() {
                let front = p.stop_tile(heading).expect("its own heading");
                let tiles = (0..need)
                    .map(|k| {
                        let from_end = if heading == p.dir { p.len - 1 - k } else { k };
                        p.tile(from_end)
                    })
                    .collect();
                out.push(PlatformStop {
                    platform: i,
                    node: (front, heading),
                    tiles,
                });
            }
        }
        out
    }

    /// The kind of track a rail station's platforms stand on.
    pub fn station_track(&self, id: StationId) -> Option<TrackKind> {
        let s = self.station(id).filter(|s| s.is_rail())?;
        s.platforms
            .first()
            .and_then(|p| self.rail.get(p.start))
            .map(|k| k.kind)
    }

    /// Whether a train `length_m` metres long fits at least one platform of
    /// station `id`.
    pub fn train_fits(&self, id: StationId, length_m: f32) -> bool {
        !self.platform_stops(id, length_m).is_empty()
    }

    /// A vehicle of `owner` takes up to `room` of `what` from station `id`
    /// (the loading half of a stop call, for trains with mixed wagons): the
    /// station and town count who boarded and the station is marked served.
    /// Returns how many were taken (0 if the station is not the owner's or
    /// doesn't gather it).
    pub fn station_load(
        &mut self,
        id: StationId,
        owner: CompanyId,
        what: Carries,
        room: u32,
    ) -> u32 {
        let today = self.day();
        let Some(st) = self.station_mut(id).filter(|s| s.owner == owner) else {
            return 0;
        };
        let Some(loaded) = st.take(what, room) else {
            return 0;
        };
        st.boarded_month += loaded;
        st.last_pickup = Some(today);
        let town = st.town;
        if what == Carries::Passengers
            && let Some(t) = town
        {
            self.towns[t as usize].boarded_month += loaded;
        }
        loaded
    }

    /// `count` of `what`, loaded at station `from` `days` ago, arrive at
    /// station `id` (the unloading half of a stop call): if the station takes
    /// it, returns the fare or freight pay and feeds the industry or depot
    /// that takes cargo; otherwise 0 and the caller keeps its load. The caller
    /// books the income.
    pub fn station_unload(
        &mut self,
        id: StationId,
        what: Carries,
        from: StationId,
        count: u32,
        days: u64,
    ) -> Money {
        let Some(st) = self.station(id) else { return 0 };
        if from == id || !self.station_accepts(st, what) {
            return 0;
        }
        let here = st.tile;
        let dist = self
            .station(from)
            .map_or(0, |f| self.distance_m(f.tile, here));
        let pay = self.delivery_pay(what, dist, days) * count as Money;
        if let Carries::Cargo(c) = what {
            self.deliver(here, c, count);
        }
        if let Some(st) = self.station_mut(id) {
            st.delivered_month += count;
        }
        pay
    }

    /// Every tile within reach of these platforms, in tile order (for
    /// previews).
    pub fn platforms_catchment(&self, platforms: &[Platform]) -> Vec<Tile> {
        let r = self.catchment_reach();
        let size = self.size as i64;
        let mut out = std::collections::BTreeSet::new();
        for t in platforms.iter().flat_map(|p| p.tiles()) {
            for dz in -r..=r {
                for dx in -r..=r {
                    let (x, z) = (t.0 as i64 + dx, t.1 as i64 + dz);
                    if x >= 0 && z >= 0 && x < size && z < size {
                        out.insert((x as u32, z as u32));
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// People within reach of these platforms.
    pub fn platforms_population(&self, platforms: &[Platform]) -> u32 {
        let r = self.catchment_reach();
        self.houses
            .iter()
            .filter(|h| platforms.iter().any(|p| p.near(h.tile, r)))
            .map(|h| h.people())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_gathers_one_thing() {
        assert!(StationKind::Bus.gathers_passengers() && !StationKind::Bus.gathers_cargo());
        assert!(StationKind::Truck.gathers_cargo() && !StationKind::Truck.gathers_passengers());
    }

    #[test]
    fn stops_go_on_straight_road_only() {
        let (n, e, s, w) = (Dir::N.bit(), Dir::E.bit(), Dir::S.bit(), Dir::W.bit());
        assert!(straight(n | s) && straight(e | w) && straight(n) && straight(w));
        assert!(!straight(n | e) && !straight(n | e | s) && !straight(0));
    }

    // ---- rail stations ----

    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::industry::IndustryKind;
    use crate::sim::towns::{House, Zone};
    use crate::sim::vehicles::{State, Vehicle, VehicleKind};

    /// An empty world with a straight track east along row `z` from `x0`..`x1`
    /// (inclusive), owned by the player.
    fn railway(z: u32, x0: u32, x1: u32) -> (World, Sim) {
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 1);
        s.industries.clear();
        s.houses.clear();
        s.after_load();
        track(&w, &mut s, z, x0, x1);
        (w, s)
    }

    fn track(w: &World, s: &mut Sim, z: u32, x0: u32, x1: u32) {
        let path = (x0..=x1).map(|x| (x, z)).collect();
        s.apply(
            w,
            PLAYER,
            &Command::BuildTrack {
                path,
                kind: TrackKind::Heavy,
            },
        )
        .unwrap();
    }

    fn run(from: Tile, to: Tile) -> Vec<PlatformSpec> {
        vec![PlatformSpec { from, to }]
    }

    fn station(runs: Vec<PlatformSpec>) -> Command {
        Command::BuildRailStation {
            runs,
            station: None,
        }
    }

    fn why(r: Result<Money, Refusal>) -> String {
        r.unwrap_err().reason
    }

    #[test]
    fn platforms_are_runs_of_plain_straight_track() {
        let (w, mut s) = railway(60, 20, 40);
        let ok = station(run((22, 60), (29, 60)));
        // A new station: the building plus a platform price per tile.
        let cost = s.price(Price::Stop(StationKind::Rail)) + 8 * s.price(Price::RailPlatform);
        assert_eq!(s.quote(&w, PLAYER, &ok), Ok(cost));
        // Runs are straight lines of whole tiles, either end first, long
        // enough, and on track.
        assert_eq!(
            s.quote(&w, PLAYER, &station(run((29, 60), (22, 60)))),
            Ok(cost)
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((22, 60), (24, 62))))),
            "PLATFORMS RUN IN STRAIGHT LINES"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((22, 60), (22, 60))))),
            "PLATFORMS RUN IN STRAIGHT LINES"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((22, 61), (24, 61))))),
            "PLATFORMS GO ON YOUR OWN TRACK"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((22, 60), (22, 61))))),
            "PLATFORMS NEED PLAIN STRAIGHT TRACK"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((10, 60), (22, 60))))),
            "PLATFORMS GO ON YOUR OWN TRACK"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((20, 60), (90, 60))))),
            "PLATFORM TOO LONG"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(vec![]))),
            "A STATION NEEDS A PLATFORM"
        );
        // Someone else's track is not yours to put a platform on.
        assert!(why(s.quote(&w, 1, &ok)).starts_with("OWNED BY"));
        // A junction, a bend or a dead end is not plain straight track.
        s.apply(
            &w,
            PLAYER,
            &Command::BuildTrack {
                path: vec![(31, 60), (32, 59)],
                kind: TrackKind::Heavy,
            },
        )
        .unwrap();
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((30, 60), (33, 60))))),
            "PLATFORMS NEED PLAIN STRAIGHT TRACK"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((38, 60), (41, 60))))),
            "PLATFORMS NEED PLAIN STRAIGHT TRACK"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((39, 60), (40, 60))))),
            "PLATFORMS NEED PLAIN STRAIGHT TRACK"
        );
        // Vertical runs need north-south track.
        track(&w, &mut s, 70, 20, 21);
        assert!(s.rail.straight((20, 70)).is_none(), "an end is a dead end");
        s.apply(
            &w,
            PLAYER,
            &Command::BuildTrack {
                path: (50..56).map(|z| (50, z)).collect(),
                kind: TrackKind::Heavy,
            },
        )
        .unwrap();
        assert!(
            s.quote(&w, PLAYER, &station(run((50, 51), (50, 54))))
                .is_ok()
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((22, 60), (22, 60))))),
            "PLATFORMS RUN IN STRAIGHT LINES"
        );
    }

    #[test]
    fn stations_stay_off_level_crossings_and_each_other() {
        let (w, mut s) = railway(60, 20, 40);
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: (55..66).map(|z| (30, z)).collect(),
            },
        )
        .unwrap();
        assert!(
            s.roads.has((30, 60)) && s.rail.has((30, 60)),
            "a level crossing"
        );
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((28, 60), (32, 60))))),
            "NO STATIONS ON LEVEL CROSSINGS"
        );
        let cmd = station(run((22, 60), (26, 60)));
        s.apply(&w, PLAYER, &cmd).unwrap();
        assert_eq!(
            why(s.quote(&w, PLAYER, &station(run((26, 60), (28, 60))))),
            "ALREADY A STATION HERE"
        );
        // A road may not cross a platform either.
        let road = Command::BuildRoad {
            path: (55..66).map(|z| (24, z)).collect(),
        };
        assert_eq!(why(s.quote(&w, PLAYER, &road)), "STATION IN THE WAY");
        // And the stop tools see it.
        assert!(s.station_at((24, 60)).is_some() && s.rail_station_at((26, 60)).is_some());
        assert_eq!(s.tile_use((24, 60)).rail_station, Some(s.stations[0].id));
        assert_eq!(s.tile_use((27, 60)).rail_station, None);
    }

    #[test]
    fn station_tiles_are_locked_against_track_edits() {
        let (w, mut s) = railway(60, 20, 40);
        s.apply(&w, PLAYER, &station(run((22, 60), (29, 60))))
            .unwrap();
        let id = s.stations[0].id;
        let build = |p: Vec<Tile>| Command::BuildTrack {
            path: p,
            kind: TrackKind::Heavy,
        };
        // No branch off a platform tile; a branch next to it is fine.
        assert_eq!(
            why(s.quote(&w, PLAYER, &build(vec![(25, 60), (26, 59)]))),
            "STATION IN THE WAY"
        );
        assert!(
            s.quote(&w, PLAYER, &build(vec![(31, 60), (32, 59)]))
                .is_ok()
        );
        // Running over it adds nothing, so costs nothing.
        assert_eq!(
            s.quote(
                &w,
                PLAYER,
                &build(vec![(20, 60), (21, 60), (22, 60), (23, 60)])
            ),
            Ok(0)
        );
        // No lifting a platform tile, or the tile next to its end (that would
        // cut the end tile's link), but track further off goes.
        for t in [(25, 60), (22, 60), (29, 60), (21, 60), (30, 60)] {
            let lift = Command::RemoveTrack { tiles: vec![t] };
            assert_eq!(
                why(s.quote(&w, PLAYER, &lift)),
                "STATION IN THE WAY",
                "{t:?}"
            );
        }
        assert!(
            s.quote(
                &w,
                PLAYER,
                &Command::RemoveTrack {
                    tiles: vec![(35, 60)]
                }
            )
            .is_ok()
        );
        // Removing the station frees its track, and refunds nothing but costs a little.
        let cost = s
            .quote(&w, PLAYER, &Command::RemoveStation { station: id })
            .unwrap();
        assert_eq!(
            cost,
            s.price(Price::StopRemove) + 8 * s.price(Price::RailPlatformRemove)
        );
        s.apply(&w, PLAYER, &Command::RemoveStation { station: id })
            .unwrap();
        assert!(s.stations.is_empty() && s.tile_use((25, 60)).rail_station.is_none());
        assert!(
            s.quote(
                &w,
                PLAYER,
                &Command::RemoveTrack {
                    tiles: vec![(25, 60)]
                }
            )
            .is_ok()
        );
    }

    #[test]
    fn a_station_is_a_set_of_parallel_runs() {
        let (w, mut s) = railway(60, 20, 40);
        track(&w, &mut s, 62, 24, 44);
        track(&w, &mut s, 70, 24, 44);
        track(&w, &mut s, 62 + 10, 24, 44);
        let two = station(vec![
            PlatformSpec {
                from: (24, 60),
                to: (30, 60),
            },
            PlatformSpec {
                from: (26, 62),
                to: (34, 62),
            },
        ]);
        let cost = s.price(Price::Stop(StationKind::Rail)) + 16 * s.price(Price::RailPlatform);
        assert_eq!(s.quote(&w, PLAYER, &two), Ok(cost));
        // Too far apart, or not overlapping along the line.
        let far = station(vec![
            PlatformSpec {
                from: (24, 60),
                to: (30, 60),
            },
            PlatformSpec {
                from: (26, 70),
                to: (34, 70),
            },
        ]);
        assert_eq!(why(s.quote(&w, PLAYER, &far)), "PLATFORMS TOO FAR APART");
        let apart = station(vec![
            PlatformSpec {
                from: (24, 60),
                to: (28, 60),
            },
            PlatformSpec {
                from: (32, 62),
                to: (38, 62),
            },
        ]);
        assert_eq!(
            why(s.quote(&w, PLAYER, &apart)),
            "PLATFORMS MUST OVERLAP ALONG THE LINE"
        );
        s.apply(&w, PLAYER, &two).unwrap();
        assert_eq!(s.stations.len(), 1);
        assert_eq!(s.stations[0].platforms.len(), 2);
        assert_eq!(s.stations[0].kind, StationKind::Rail);
        // More platforms join an existing station, at the platform price only.
        let id = s.stations[0].id;
        let more = Command::BuildRailStation {
            runs: run((30, 62), (34, 62)),
            station: Some(id),
        };
        assert_eq!(why(s.quote(&w, PLAYER, &more)), "ALREADY A STATION HERE");
        track(&w, &mut s, 64, 24, 44);
        let more = Command::BuildRailStation {
            runs: run((28, 64), (36, 64)),
            station: Some(id),
        };
        assert_eq!(
            s.apply(&w, PLAYER, &more),
            Ok(9 * s.price(Price::RailPlatform))
        );
        assert_eq!(s.station(id).unwrap().platforms.len(), 3);
        assert_eq!(s.stations.len(), 1);
        let theirs = Command::BuildRailStation {
            runs: run((28, 64), (36, 64)),
            station: Some(id),
        };
        assert_eq!(why(s.quote(&w, 1, &theirs)), "NOT YOUR STATION");
        let other = Command::BuildRailStation {
            runs: vec![],
            station: Some(99),
        };
        assert_eq!(why(s.quote(&w, PLAYER, &other)), "NO SUCH STATION");
    }

    #[test]
    fn councils_permit_stations_in_town() {
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 1);
        s.industries.clear();
        let (home, town) = (s.houses[0].tile, s.houses[0].town);
        // Track through town, then the town turns against the company.
        let (a, b) = ((home.0, home.1 + 3), (home.0 + 6, home.1 + 3));
        let path: Vec<Tile> = (a.0..=b.0).map(|x| (x, a.1)).collect();
        s.houses.clear();
        s.after_load();
        s.apply(
            &w,
            PLAYER,
            &Command::BuildTrack {
                path,
                kind: TrackKind::Heavy,
            },
        )
        .unwrap();
        let cmd = station(run((a.0 + 1, a.1), (b.0 - 1, b.1)));
        let r = s.quote(&w, PLAYER, &cmd);
        assert!(r.is_ok(), "{r:?}");
        s.adjust_rating(town, PLAYER, -1000);
        if s.town_at(a) == Some(town) {
            assert!(why(s.quote(&w, PLAYER, &cmd)).contains("COUNCIL REFUSES"));
        }
    }

    #[test]
    fn trains_find_where_they_fit() {
        let (w, mut s) = railway(60, 20, 60);
        s.apply(&w, PLAYER, &station(run((22, 60), (31, 60))))
            .unwrap();
        let id = s.stations[0].id;
        // 10 tiles of 6 m: a 60 m train fills it, a 61 m one doesn't fit.
        let stops = s.platform_stops(id, 60.0);
        assert_eq!(stops.len(), 2, "one platform, two directions");
        let east = stops.iter().find(|p| p.node.1 == Dir8::E).unwrap();
        assert_eq!(east.node.0, (31, 60));
        assert_eq!(east.tiles.first(), Some(&(31, 60)));
        assert_eq!(east.tiles.last(), Some(&(22, 60)));
        let west = stops.iter().find(|p| p.node.1 == Dir8::W).unwrap();
        assert_eq!(west.node.0, (22, 60));
        assert_eq!(west.tiles.last(), Some(&(31, 60)));
        let short = s.platform_stops(id, 24.0);
        assert_eq!(short[0].tiles.len(), 4);
        assert!(s.train_fits(id, 60.0) && !s.train_fits(id, 61.0));
        assert_eq!(s.platform_at((25, 60)), Some((id, 0)));
        assert_eq!(s.platform_at((32, 60)), None);
        // A road stop has no platforms.
        assert!(s.platform_stops(99, 10.0).is_empty());
    }

    #[test]
    fn a_long_platform_reaches_from_its_whole_length() {
        let (w, mut s) = railway(60, 20, 70);
        s.apply(&w, PLAYER, &station(run((22, 60), (60, 60))))
            .unwrap();
        let st = s.stations[0].clone();
        let r = s.catchment_reach() as u32;
        assert!(r >= 3);
        // Over the whole length, but only so far to the side and the ends.
        for t in [
            (22, 60 - r),
            (60, 60 + r),
            (41, 60 - r),
            (22 - r, 60),
            (60 + r, 60),
        ] {
            assert!(s.station_covers(&st, t), "{t:?}");
        }
        for t in [
            (22, 60 + r + 1),
            (41, 60 - r - 1),
            (22 - r - 1, 60),
            (60 + r + 1, 60),
        ] {
            assert!(!s.station_covers(&st, t), "{t:?}");
        }
        // A house by one end counts, and so does an industry by the other.
        let house = |x: u32, z: u32| House {
            tile: (x, z),
            town: 0,
            population: 40,
            style: 0,
            zone: Zone::Residential,
            tier: 0,
            jobs: 0,
        };
        s.add_house(house(22, 60 - r));
        s.add_house(house(5, 5));
        assert_eq!(s.station_population(&st), 40);
        assert_eq!(s.catchment_population(st.tile), 40, "asked by tile too");
        assert!(s.accepts(&st));
        s.add_industry(IndustryKind::Mine, (60, 60 + 3));
        let ind = s.industries.last().unwrap();
        assert!(s.station_reaches(&st, ind));
        assert!(
            s.supplies_cargo(st.tile, Cargo::Ore),
            "by the station's tile too"
        );
    }

    /// A stand-in for a train: a vehicle calling at `route`'s stops.
    fn caller(route: Vec<StationId>, kind: VehicleKind) -> Vehicle {
        Vehicle {
            id: 1,
            owner: PLAYER,
            name: "TEST 1".into(),
            kind,
            line: 0,
            route,
            next: 0,
            state: State::Driving,
            pos: [0.0, 0.0],
            prev: [0.0, 0.0],
            heading: 0.0,
            prev_heading: 0.0,
            waypoints: Vec::new(),
            path: Vec::new(),
            cargo: Vec::new(),
            capacity: 1000,
            model: 0,
            breakdown: 0,
            freight: None,
            profit_this_year: 0,
            profit_last_year: 0,
            bought_day: 0,
            train: None,
        }
    }

    #[test]
    fn rail_stations_gather_and_load_passengers_through_the_stop_call() {
        let (w, mut s) = railway(60, 20, 70);
        s.apply(&w, PLAYER, &station(run((22, 60), (40, 60))))
            .unwrap();
        let id = s.stations[0].id;
        for x in [22, 31, 40] {
            s.add_house(House {
                tile: (x, 57),
                town: 0,
                population: 400,
                style: 0,
                zone: Zone::Residential,
                tier: 0,
                jobs: 0,
            });
        }
        // Nobody comes until something calls there.
        for _ in 0..3 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        assert_eq!(s.station(id).unwrap().waiting, 0);
        s.vehicles.push(caller(vec![id], VehicleKind::Bus));
        for _ in 0..4 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        let waiting = s.station(id).unwrap().waiting;
        assert!(
            waiting > 0,
            "served, so passengers gather from the whole platform"
        );
        // Pick them up with the shared stop-call path.
        s.vehicles[0].state = State::Driving;
        s.vehicles[0].waypoints.clear();
        s.step(&w);
        let v = &s.vehicles[0];
        assert!(v.passengers() > 0, "boarded {}", v.passengers());
        assert!(s.station(id).unwrap().boarded_month > 0);
        assert!(s.station(id).unwrap().last_pickup.is_some());
    }

    #[test]
    fn rail_stations_load_and_unload_cargo_and_pay() {
        let (w, mut s) = railway(60, 20, 70);
        s.apply(&w, PLAYER, &station(run((22, 60), (30, 60))))
            .unwrap();
        s.apply(&w, PLAYER, &station(run((50, 60), (58, 60))))
            .unwrap();
        let (a, b) = (s.stations[0].id, s.stations[1].id);
        // A farm by the first, a depot by the end of the second's platform.
        s.add_industry(IndustryKind::Farm, (22, 56));
        s.add_industry(
            IndustryKind::Depot,
            (58 + s.catchment_reach() as u32 - 1, 60),
        );
        s.vehicles.push(caller(vec![a, b], VehicleKind::Truck));
        s.vehicles[0].freight = Some(Cargo::Food);
        for _ in 0..30 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        assert!(
            s.station(a).unwrap().cargo[Cargo::Food.index()] > 0,
            "the farm hands food to the station"
        );
        assert!(s.station_accepts(s.station(b).unwrap(), Carries::Cargo(Cargo::Food)));
        // Loading and unloading directly, as a train with wagons would.
        s.station_mut(a).unwrap().cargo[Cargo::Food.index()] = 50;
        assert_eq!(
            s.station_load(a, 1, Carries::Cargo(Cargo::Food), 30),
            0,
            "not their station"
        );
        assert_eq!(
            s.station_load(a, PLAYER, Carries::Cargo(Cargo::Food), 30),
            30
        );
        assert_eq!(
            s.station_load(a, PLAYER, Carries::Cargo(Cargo::Ore), 30),
            0,
            "none of that here"
        );
        assert_eq!(s.station(a).unwrap().cargo[Cargo::Food.index()], 20);
        let before = s.industries.iter().map(|i| i.received_month).sum::<u32>();
        assert_eq!(
            s.station_unload(a, Carries::Cargo(Cargo::Food), a, 30, 2),
            0,
            "not at its own stop"
        );
        assert_eq!(
            s.station_unload(b, Carries::Cargo(Cargo::Ore), a, 30, 2),
            0,
            "nothing takes ore"
        );
        let pay = s.station_unload(b, Carries::Cargo(Cargo::Food), a, 30, 2);
        assert!(pay > 0);
        assert_eq!(
            s.industries.iter().map(|i| i.received_month).sum::<u32>(),
            before + 30,
            "the depot got it, though it is beside the platform's far end"
        );
        assert!(s.station(b).unwrap().delivered_month >= 30);
    }

    #[test]
    fn rail_stations_survive_a_save() {
        let (w, mut s) = railway(60, 20, 40);
        s.apply(&w, PLAYER, &station(run((22, 60), (29, 60))))
            .unwrap();
        let json = serde_json::to_string(&s.stations).unwrap();
        let back: Vec<Station> = serde_json::from_str(&json).unwrap();
        assert_eq!(back[0].platforms, s.stations[0].platforms);
        // An old stop has no platforms and loads as before.
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v[0].as_object_mut().unwrap().remove("platforms");
        let old: Vec<Station> = serde_json::from_value(v).unwrap();
        assert!(old[0].platforms.is_empty());
    }
}
