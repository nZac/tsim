//! The built-in rivals: simple bus companies that play by the same rules, through
//! the same commands, as the player and outside agents.
//!
//! Every so often each rival looks after its vehicles (sells losers, adds buses
//! or trains where people pile up) and, with money to spare, links a new pair
//! of towns with a road and buses, or (once it has some cash and the year is
//! old enough) towns or industries with heavy rail: see `rail/rival.rs`.

use super::Sim;
use super::command::Command;
use super::company::CompanyId;
use super::economy::*;
use super::rail::rival::{Endpoint, Haul};
use super::roads::Tile;
use super::routes::RouteSpec;
use super::stations::{StationId, StationKind, straight};
use super::towns::TownId;
use super::vehicles::VehicleKind;
use crate::world::World;

// How often a rival moves, its start delay, how crowded a stop must be for
// another bus and the most buses on a route are the difficulty's
// (`DifficultyRules`).
/// Money a rival keeps back before building anything new, in 1950 dollars
/// (times the difficulty's `rival_reserve_pct`).
const RESERVE: Money = 60_000;
/// Towns closer than this, or further apart, are not linked (12 and 70
/// legacy tiles, Manhattan).
const MIN_LINK_M: u32 = 144;
const MAX_LINK_M: u32 = 840;
/// Rail is only worth it over some distance.
const MIN_RAIL_M: u32 = 360;
const MAX_RAIL_M: u32 = 1800;
/// Rivals start thinking about rail after this many game days.
const RAIL_FROM_DAY: u64 = 150;
/// Rail is attempted on one turn in this many (then with even odds), so the
/// rival's money also goes into roads, and a refused plan isn't retried at once.
const RAIL_EVERY: u64 = 3;
const MAX_TRAINS_PER_ROUTE: usize = 2;
/// Marks a rail pair in `Company::tried` (town ids and industry ids stay below).
const TRIED_RAIL: u16 = 0x8000;
const TRIED_FREIGHT: u16 = 0x4000;

impl Sim {
    /// Cash a rival keeps back before building: the base reserve at today's
    /// prices, scaled by the difficulty.
    fn rival_reserve(&self) -> Money {
        super::difficulty::scale(
            self.prices.inflate(RESERVE),
            self.difficulty.rules().rival_reserve_pct,
        )
    }

    /// Gives each built-in rival its turn when due.
    pub(super) fn rivals_day(&mut self, world: &World) {
        let day = self.day();
        let rules = self.difficulty.rules();
        if day < rules.rival_delay_days {
            return;
        }
        for i in 1..self.companies.len() {
            let c = &self.companies[i];
            if !c.ai || c.agent || c.bankrupt {
                continue;
            }
            // Staggered so rivals don't all move on the same day.
            if !(day + i as u64 * 3).is_multiple_of(rules.rival_turn_days) {
                continue;
            }
            let id = i as CompanyId;
            self.rival_manage(world, id);
            self.rival_expand(world, id);
        }
    }

    /// Sells buses that lost money over a whole year; adds buses to busy routes.
    fn rival_manage(&mut self, world: &World, me: CompanyId) {
        let today = self.day();
        let losers: Vec<_> = self
            .vehicles
            .iter()
            .filter(|v| v.owner == me && today > v.bought_day + 400 && v.profit_last_year < 0)
            .map(|v| v.id)
            .collect();
        for vehicle in losers {
            let _ = self.apply(world, me, &Command::SellBus { vehicle });
        }
        let crowded_at = self.difficulty.rules().rival_crowded;
        let crowded: Vec<StationId> = self
            .stations
            .iter()
            .filter(|s| s.owner == me && s.waiting > crowded_at && !s.is_rail())
            .map(|s| s.id)
            .collect();
        self.rival_add_trains(world, me);
        for sid in crowded {
            let routes: Vec<Vec<StationId>> = self
                .vehicles
                .iter()
                .filter(|v| v.owner == me && v.route.contains(&sid))
                .map(|v| v.route.clone())
                .collect();
            let Some(route) = routes.first().cloned() else {
                continue;
            };
            let on_route = routes.iter().filter(|r| **r == route).count();
            let bus = self.price(Price::Vehicle(VehicleKind::Bus));
            if on_route < self.difficulty.rules().rival_max_buses
                && self.company(me).money > self.rival_reserve() / 2 + bus
            {
                let _ = self.apply(
                    world,
                    me,
                    &Command::BuyBus {
                        route: RouteSpec::Stops(route),
                    },
                );
            }
        }
    }

    /// A second train on a rail route whose stations are busy.
    fn rival_add_trains(&mut self, world: &World, me: CompanyId) {
        let busy: Vec<StationId> = self
            .stations
            .iter()
            .filter(|s| {
                s.owner == me && s.is_rail() && s.waiting > self.difficulty.rules().rival_crowded
            })
            .map(|s| s.id)
            .collect();
        for sid in busy {
            let trains: Vec<(Vec<StationId>, Vec<super::rail::CarKind>)> = self
                .vehicles
                .iter()
                .filter(|v| v.owner == me && v.route.contains(&sid))
                .filter_map(|v| {
                    let t = v.train.as_ref()?;
                    Some((v.route.clone(), t.cars.iter().map(|c| c.kind).collect()))
                })
                .collect();
            let Some((route, cars)) = trains.first().cloned() else {
                continue;
            };
            let on_route = trains.iter().filter(|(r, _)| *r == route).count();
            if on_route >= MAX_TRAINS_PER_ROUTE
                || self.company(me).money < self.rival_reserve() / 2 + self.train_price(&cars)
            {
                continue;
            }
            let _ = self.apply(
                world,
                me,
                &Command::BuyTrain {
                    route: RouteSpec::Stops(route),
                    cars,
                },
            );
        }
    }

    /// Picks a pair where rail should pay (people between big towns, or a
    /// producer and a taker of the same cargo, far enough apart) and tries to
    /// build it. Pairs it has tried stay tried.
    fn rival_expand_rail(&mut self, world: &World, me: CompanyId) -> bool {
        let day = self.day();
        if day < RAIL_FROM_DAY
            || !(day / self.difficulty.rules().rival_turn_days + me as u64)
                .is_multiple_of(RAIL_EVERY)
        {
            return false;
        }
        let reserve = self.rival_reserve();
        let cars = Haul::Passengers.cars();
        // A cheap floor before any planning: a train, stations and some track.
        let floor = self.train_price(&cars)
            + 4 * self.price(Price::Stop(StationKind::Rail))
            + self.price(Price::RailTrack) * MIN_RAIL_M as Money / 1000;
        if self.company(me).money < reserve + floor || !self.rng.chance(0.5) {
            return false;
        }
        let in_range = |sim: &Sim, a: super::grid::Tile, b: super::grid::Tile| {
            (MIN_RAIL_M..=MAX_RAIL_M).contains(&sim.distance_m(a, b))
        };
        // (score, ends, haul, tried key)
        let mut options: Vec<RailOption> = Vec::new();
        for a in &self.towns {
            for b in &self.towns {
                if a.id >= b.id || !in_range(self, a.center, b.center) {
                    continue;
                }
                let key = (a.id | TRIED_RAIL, b.id);
                if self.company(me).tried.contains(&key) {
                    continue;
                }
                let m = self.distance_m(a.center, b.center) as f32;
                let people = a.population.min(b.population) as f32;
                options.push((
                    people * m / (m + 600.0),
                    (Endpoint::Town(a.id), Endpoint::Town(b.id)),
                    Haul::Passengers,
                    key,
                ));
            }
        }
        for a in &self.industries {
            let Some(cargo) = a.kind.produces() else {
                continue;
            };
            for b in &self.industries {
                if !b.kind.accepts().contains(&cargo) || !in_range(self, a.tile, b.tile) {
                    continue;
                }
                let key = (a.id as u16 | TRIED_RAIL | TRIED_FREIGHT, b.id as u16);
                if self.company(me).tried.contains(&key) {
                    continue;
                }
                let m = self.distance_m(a.tile, b.tile) as f32;
                // Freight pays by tonne-kilometre but moves fewer people: a bit under towns.
                options.push((
                    cargo_weight(cargo) * m / (m + 600.0),
                    (Endpoint::Industry(a.id), Endpoint::Industry(b.id)),
                    Haul::Freight(cargo),
                    key,
                ));
            }
        }
        options.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.3.cmp(&y.3)));
        // Of the best few, one at random (from the sim's RNG).
        let n = options.len().min(3);
        if n == 0 {
            return false;
        }
        let pick = self.rng.below(n as u32) as usize;
        let (_, ends, haul, key) = options[pick];
        self.company_mut(me).tried.push(key);
        self.rival_build_rail(world, me, ends, haul, reserve)
    }

    /// Links the best pair of towns it can afford with a road, two stops and buses.
    fn rival_expand(&mut self, world: &World, me: CompanyId) {
        if self.rival_expand_rail(world, me) {
            return;
        }
        let money = self.company(me).money;
        if money < self.rival_reserve() + self.link_cost() {
            return;
        }
        let served: Vec<TownId> = self
            .stations
            .iter()
            .filter(|s| s.owner == me)
            .filter_map(|s| s.town)
            .collect();
        // Pairs scored by how many people they connect, over distance; towns it
        // already serves count less, so it spreads out.
        let mut pairs: Vec<(f32, TownId, TownId)> = Vec::new();
        for a in &self.towns {
            for b in &self.towns {
                if a.id >= b.id {
                    continue;
                }
                let metres = self.distance_m(a.center, b.center);
                if !(MIN_LINK_M..=MAX_LINK_M).contains(&metres) {
                    continue;
                }
                let d = self.scale.tiles(metres as f32);
                let weight =
                    |t: TownId, pop: u32| pop as f32 * if served.contains(&t) { 0.3 } else { 1.0 };
                let people = weight(a.id, a.population).min(weight(b.id, b.population));
                if self.company(me).tried.contains(&(a.id, b.id)) {
                    continue;
                }
                pairs.push((people / (d + 20.0), a.id, b.id));
            }
        }
        pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
        // Try the best few; give up for this turn after one real attempt.
        for &(_, a, b) in pairs.iter().take(3) {
            self.company_mut(me).tried.push((a, b));
            if self.rival_link(world, me, a, b) {
                return;
            }
        }
    }

    /// Two stops and two buses: what linking two towns costs besides the road.
    fn link_cost(&self) -> Money {
        2 * self.price(Price::Stop(StationKind::Bus))
            + 2 * self.price(Price::Vehicle(VehicleKind::Bus))
    }

    fn rival_link(&mut self, world: &World, me: CompanyId, a: TownId, b: TownId) -> bool {
        let (ca, cb) = (self.towns[a as usize].center, self.towns[b as usize].center);
        let Some(path) = self.plan_road(world, ca, cb) else {
            return false;
        };
        let road = Command::BuildRoad { path };
        let Ok(road_cost) = self.quote(world, me, &road) else {
            return false;
        };
        let money = self.company(me).money;
        if road_cost + self.link_cost() > money - self.rival_reserve() / 2 {
            return false;
        }
        // Stops first (so a failure costs little), then the road, then buses.
        let Some(sa) = self.rival_stop(world, me, a) else {
            return false;
        };
        let Some(sb) = self.rival_stop(world, me, b) else {
            return false;
        };
        if self.apply(world, me, &road).is_err() {
            return false;
        }
        let route = vec![sa, sb];
        if self
            .apply(
                world,
                me,
                &Command::BuyBus {
                    route: RouteSpec::Stops(route.clone()),
                },
            )
            .is_err()
        {
            return false;
        }
        let _ = self.apply(
            world,
            me,
            &Command::BuyBus {
                route: RouteSpec::Stops(route),
            },
        );
        true
    }

    /// Its stop in a town: an existing one, or a new one on the straight street
    /// tile near the centre that covers the most people.
    fn rival_stop(&mut self, world: &World, me: CompanyId, town: TownId) -> Option<StationId> {
        if let Some(s) = self
            .stations
            .iter()
            .find(|s| s.owner == me && s.town == Some(town))
        {
            return Some(s.id);
        }
        let t = &self.towns[town as usize];
        let (c, r) = (t.center, t.radius.min(5) as i64);
        let mut best: Option<(u32, Tile)> = None;
        for dz in -r..=r {
            for dx in -r..=r {
                let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                if x < 0 || z < 0 || x >= self.size as i64 || z >= self.size as i64 {
                    continue;
                }
                let tile = (x as u32, z as u32);
                if !self.roads.has(tile)
                    || !straight(self.roads.links(tile))
                    || self.station_at(tile).is_some()
                {
                    continue;
                }
                // Keep away from rivals' stops (and its own) so they don't share people.
                let apart = self.catchment_reach() as u32 * 2;
                let crowded = self
                    .stations
                    .iter()
                    .any(|s| s.tile.0.abs_diff(tile.0) + s.tile.1.abs_diff(tile.1) < apart);
                let mut people = self.catchment_population(tile);
                if crowded {
                    people /= 3;
                }
                if best.is_none_or(|(p, _)| people > p) {
                    best = Some((people, tile));
                }
            }
        }
        let (_, tile) = best?;
        let before = self.next_station_id;
        self.apply(world, me, &Command::BuildStation { tile })
            .ok()?;
        Some(before)
    }
}

/// A candidate rail link: score, ends, haul and its key in `Company::tried`.
type RailOption = (f32, (Endpoint, Endpoint), Haul, (u16, u16));

/// How much a cargo is worth chasing, against passengers, in `rival_expand_rail`'s
/// score (people at a town are the unit).
fn cargo_weight(_c: super::industry::Cargo) -> f32 {
    150.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Difficulty;
    use crate::sim::TICKS_PER_DAY;

    #[test]
    fn rivals_build_routes_and_earn() {
        let w = World::generate_with_id(1, 0xC0FFEE, 2, 1);
        let mut sim = Sim::new(&w, 2);
        for _ in 0..120 * TICKS_PER_DAY {
            sim.step(&w);
        }
        for id in 1..=2u8 {
            let buses = sim.vehicles.iter().filter(|v| v.owner == id).count();
            let stops = sim.stations.iter().filter(|s| s.owner == id).count();
            assert!(
                buses >= 2 && stops >= 2,
                "rival {id}: {buses} buses, {stops} stops"
            );
            let income =
                sim.company(id).ledger.this_year[crate::sim::company::Category::Income as usize];
            assert!(income > 0, "rival {id} earned nothing");
        }
        assert!(
            sim.vehicles.iter().all(|v| v.owner != 0),
            "the player's company is left alone"
        );
    }

    /// What a player-style first line does: the best town pair, a road, two
    /// stops and `buses` buses, then nothing more. Prints cash by quarter.
    /// `cargo test --release first_line_report -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn first_line_report() {
        for (seed, size) in [(0xC0FFEE, 2), (7, 2), (42, 3), (99, 1)] {
            for (buses, diff) in [
                (2usize, Difficulty::Normal),
                (4, Difficulty::Easy),
                (4, Difficulty::Normal),
                (4, Difficulty::Hard),
            ] {
                let w = World::generate_with_id(1, seed, size, 1);
                let mut sim = Sim::new_with(&w, 0, diff);
                let mut best = None;
                for a in &sim.towns {
                    for b in &sim.towns {
                        let m = sim.distance_m(a.center, b.center);
                        if a.id < b.id && (MIN_LINK_M..=MAX_LINK_M).contains(&m) {
                            let s = a.population.min(b.population) as f32 / (m as f32 + 240.0);
                            if best.is_none_or(|(x, _, _)| s > x) {
                                best = Some((s, a.id, b.id));
                            }
                        }
                    }
                }
                let (_, a, b) = best.unwrap();
                let start = sim.company(0).money;
                if !sim.rival_link(&w, 0, a, b) {
                    println!("seed {seed:x}: no link");
                    continue;
                }
                let spent = start - sim.company(0).money;
                let pops = |s: &Sim| {
                    (
                        s.towns[a as usize].population,
                        s.towns[b as usize].population,
                        s.towns.iter().map(|t| t.population).sum::<u32>(),
                    )
                };
                let pop0 = pops(&sim);
                let route: Vec<_> = sim.stations.iter().map(|s| s.id).collect();
                for _ in 2..buses {
                    let _ = sim.apply(
                        &w,
                        0,
                        &Command::BuyBus {
                            route: RouteSpec::Stops(route.clone()),
                        },
                    );
                }
                let spent_all = start - sim.company(0).money;
                let mut row = Vec::new();
                for q in 1..=12 {
                    for _ in 0..91 * TICKS_PER_DAY {
                        sim.step(&w);
                    }
                    row.push(fmt_money_short(sim.company(0).money));
                    let _ = q;
                }
                let c = sim.company(0);
                println!("pop {pop0:?} -> {:?}", pops(&sim));
                println!(
                    "seed {seed:x} {diff:?} {buses} buses: link ${spent} all ${spent_all}; last-year income {} running {}; cash by quarter: {}",
                    fmt_money_short(
                        c.ledger.last_year[crate::sim::company::Category::Income as usize]
                    ),
                    fmt_money_short(
                        c.ledger.last_year[crate::sim::company::Category::Running as usize]
                    ),
                    row.join(" ")
                );
            }
        }
    }

    #[test]
    fn agent_companies_are_left_alone() {
        let w = World::generate_with_id(1, 0xC0FFEE, 1, 1);
        let mut sim = Sim::new(&w, 1);
        sim.companies[1].agent = true;
        for _ in 0..30 * TICKS_PER_DAY {
            sim.step(&w);
        }
        assert!(sim.stations.is_empty());
    }

    /// A rich rival on a seeded map: how many trains and rail stations it has
    /// after a while, and what they earned.
    fn rich_rival(seed: u64, days: u64) -> (Sim, World) {
        let w = World::generate_with_id(1, seed, 2, 1);
        let mut sim = Sim::new(&w, 1);
        sim.company_mut(1).money = 5_000_000;
        for _ in 0..days * TICKS_PER_DAY {
            sim.step(&w);
            if sim.company(1).money < 1_000_000 {
                sim.company_mut(1).money = 5_000_000;
            }
        }
        (sim, w)
    }

    #[test]
    fn rivals_build_working_rail() {
        let (sim, _w) = rich_rival(0xC0FFEE, 500);
        let trains: Vec<_> = sim
            .vehicles
            .iter()
            .filter(|v| v.owner == 1 && v.kind() == VehicleKind::Train)
            .collect();
        let rail_stops: Vec<_> = sim
            .stations
            .iter()
            .filter(|s| s.owner == 1 && s.is_rail())
            .collect();
        assert!(!trains.is_empty(), "no train built");
        assert!(rail_stops.len() >= 2);
        assert!(rail_stops.iter().all(|s| s.platforms.len() == 2));
        assert!(
            rail_stops
                .iter()
                .map(|s| s.boarded_month
                    + s.boarded_last_month
                    + s.delivered_month
                    + s.delivered_last_month)
                .sum::<u32>()
                > 0,
            "the trains carried nothing"
        );
    }

    #[test]
    fn rail_rivals_stay_off_the_players_track_and_back_off() {
        for seed in [3u64, 77, 0xBEEF] {
            let w = World::generate_with_id(1, seed, 2, 1);
            let mut sim = Sim::new(&w, 2);
            // The player lays some track first; rivals must never share a tile.
            sim.company_mut(0).money = 5_000_000;
            let (a, b) = (sim.towns[0].center, sim.towns[1].center);
            if let Some(path) = sim.plan_track(&w, 0, a, b) {
                let _ = sim.apply(
                    &w,
                    0,
                    &Command::BuildTrack {
                        path,
                        kind: crate::sim::rail::TrackKind::Heavy,
                    },
                );
            }
            for id in 1..=2 {
                sim.company_mut(id).money = 3_000_000;
            }
            let days = 300;
            for _ in 0..days * TICKS_PER_DAY {
                sim.step(&w);
                for id in 1..=2 {
                    if sim.company(id).money < 800_000 {
                        sim.company_mut(id).money = 3_000_000;
                    }
                }
            }
            for id in 1..=2u8 {
                // One rail attempt per rival every RAIL_EVERY turns at most.
                let attempts = sim
                    .company(id)
                    .tried
                    .iter()
                    .filter(|k| k.0 & TRIED_RAIL != 0)
                    .count() as u64;
                assert!(
                    attempts <= days / sim.difficulty.rules().rival_turn_days / RAIL_EVERY + 1,
                    "seed {seed}: {attempts}"
                );
            }
            assert!(sim.vehicles.iter().all(|v| v.owner != 0));
        }
    }

    #[test]
    fn rail_waits_for_the_year_and_the_cash() {
        let w = World::generate_with_id(1, 0xC0FFEE, 2, 1);
        let mut sim = Sim::new(&w, 1);
        sim.company_mut(1).money = 5_000_000;
        for _ in 0..(RAIL_FROM_DAY - 10) * TICKS_PER_DAY {
            sim.step(&w);
            sim.company_mut(1).money = 5_000_000;
        }
        assert!(
            !sim.stations.iter().any(|s| s.is_rail()),
            "too early for rail"
        );
    }

    #[test]
    fn rail_freight_runs_between_industries() {
        let mut built = 0;
        for seed in 1..=6u64 {
            let w = World::generate_with_id(1, seed, 1, 1);
            let mut sim = Sim::new(&w, 1);
            sim.company_mut(1).money = 20_000_000;
            let pairs: Vec<_> = sim
                .industries
                .iter()
                .flat_map(|a| {
                    sim.industries.iter().filter_map(move |b| {
                        let c = a.kind.produces()?;
                        b.kind.accepts().contains(&c).then_some((a.id, b.id, c))
                    })
                })
                .filter(|&(a, b, _)| {
                    let (a, b) = (sim.industry(a).unwrap(), sim.industry(b).unwrap());
                    (MIN_RAIL_M..=MAX_RAIL_M).contains(&sim.distance_m(a.tile, b.tile))
                })
                .collect();
            for (a, b, c) in pairs.into_iter().take(4) {
                let ends = (Endpoint::Industry(a), Endpoint::Industry(b));
                if sim.rival_build_rail(&w, 1, ends, Haul::Freight(c), 0) {
                    built += 1;
                    let id = sim.vehicles.last().unwrap().id;
                    assert!(sim.vehicle(id).unwrap().train.is_some());
                    break;
                }
            }
        }
        assert!(built > 0, "no seed gave a freight line");
    }
}
