//! Bus stops: where passengers wait. A stop gathers passengers from the houses
//! within its catchment each day, more when it is served often; when stops of
//! different companies cover the same houses, the better-rated one gets more.

use super::Sim;
use super::command::Refusal;
use super::company::CompanyId;
use super::economy::{Money, Price};
use super::industry::{Cargo, Industry};
use super::roads::{Dir, Tile};
use super::towns::TownId;
use super::vehicles::Carries;
use crate::world::World;
use serde::{Deserialize, Serialize};

pub type StationId = u32;

/// What a stop is for: passengers (buses) or cargo (trucks).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StationKind {
    #[default]
    Bus,
    Truck,
}

impl StationKind {
    /// "BUS STOPS": for messages.
    pub fn plural(self) -> &'static str {
        match self {
            StationKind::Bus => "BUS STOPS",
            StationKind::Truck => "TRUCK STOPS",
        }
    }

    /// Whether houses in its catchment send passengers to it.
    pub fn gathers_passengers(self) -> bool {
        self == StationKind::Bus
    }

    /// Whether industries in its catchment send cargo to it.
    pub fn gathers_cargo(self) -> bool {
        self == StationKind::Truck
    }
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
}

impl Station {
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

    pub fn station_at(&self, t: Tile) -> Option<&Station> {
        self.stations.iter().find(|s| s.tile == t)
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

    /// People living or working within reach of a stop on `t`.
    pub fn catchment_population(&self, t: Tile) -> u32 {
        self.catchment(t)
            .filter_map(|c| self.house_at(c))
            .map(|h| h.people())
            .sum()
    }

    /// Whether passengers can get off at a stop (it is near enough people).
    pub fn accepts(&self, s: &Station) -> bool {
        self.catchment_population(s.tile) >= MIN_ACCEPT_POPULATION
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
        (s.tile.0 as i64 - t.0 as i64).abs() <= r && (s.tile.1 as i64 - t.1 as i64).abs() <= r
    }

    /// Whether any tile of an industry is in a stop's catchment.
    pub fn station_reaches(&self, s: &Station, ind: &Industry) -> bool {
        ind.near(s.tile, self.catchment_reach())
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
        if self.rail.has(t) {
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
                Ok(self.price(Price::StopRemove))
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
}
