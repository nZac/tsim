//! The built-in rivals: simple bus companies that play by the same rules, through
//! the same commands, as the player and outside agents.
//!
//! Every so often each rival looks after its buses (sells losers, adds buses
//! where people pile up) and, with money to spare, links a new pair of towns.

use super::Sim;
use super::command::Command;
use super::company::CompanyId;
use super::economy::*;
use super::roads::Tile;
use super::routes::RouteSpec;
use super::stations::{StationId, StationKind, straight};
use super::towns::TownId;
use super::vehicles::VehicleKind;
use crate::world::World;

/// Days between a rival's turns.
const TURN_DAYS: u64 = 7;
/// Money a rival keeps back before building anything new, in 1950 dollars.
const RESERVE: Money = 60_000;
/// Waiting passengers at a stop that call for another bus.
const CROWDED: u32 = 70;
const MAX_BUSES_PER_ROUTE: usize = 5;
/// Towns closer than this, or further apart, are not linked (12 and 70
/// legacy tiles, Manhattan).
const MIN_LINK_M: u32 = 144;
const MAX_LINK_M: u32 = 840;

impl Sim {
    /// Gives each built-in rival its turn when due.
    pub(super) fn rivals_day(&mut self, world: &World) {
        let day = self.day();
        for i in 1..self.companies.len() {
            let c = &self.companies[i];
            if !c.ai || c.agent || c.bankrupt {
                continue;
            }
            // Staggered so rivals don't all move on the same day.
            if !(day + i as u64 * 3).is_multiple_of(TURN_DAYS) {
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
        let crowded: Vec<StationId> = self
            .stations
            .iter()
            .filter(|s| s.owner == me && s.waiting > CROWDED)
            .map(|s| s.id)
            .collect();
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
            if on_route < MAX_BUSES_PER_ROUTE
                && self.company(me).money > self.prices.inflate(RESERVE) / 2 + bus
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

    /// Links the best pair of towns it can afford with a road, two stops and buses.
    fn rival_expand(&mut self, world: &World, me: CompanyId) {
        let money = self.company(me).money;
        if money < self.prices.inflate(RESERVE) + self.link_cost() {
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
        if road_cost + self.link_cost() > money - self.prices.inflate(RESERVE) / 2 {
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
