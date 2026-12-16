//! Freight: truck stops collect what nearby industry produces, trucks carry
//! one kind of cargo along their route, and deliveries pay and feed the
//! industry (or town depot) that takes them.

use super::Sim;
use super::company::Category;
use super::economy::Money;
use super::industry::{Cargo, IndustryKind};
use super::roads::Tile;
use super::stations::{StationId, StationKind};
use super::vehicles::{Carries, Load, State};
use std::collections::HashMap;

/// Tonnes of cargo waiting at a stop beyond which it starts to spoil or be
/// sold elsewhere.
pub const CARGO_PATIENCE: u32 = 300;

impl Sim {
    /// Whether an industry near tile `t` takes this cargo.
    pub fn accepts_cargo(&self, t: Tile, c: Cargo) -> bool {
        self.industries
            .iter()
            .any(|i| i.kind.accepts().contains(&c) && i.near(t, self.catchment_reach()))
    }

    /// Whether an industry near tile `t` makes this cargo.
    pub fn supplies_cargo(&self, t: Tile, c: Cargo) -> bool {
        self.industries
            .iter()
            .any(|i| i.kind.produces() == Some(c) && i.near(t, self.catchment_reach()))
    }

    /// Cargo a truck on these stops could carry: made near one stop and taken
    /// near another.
    pub fn route_cargoes(&self, stops: &[StationId]) -> Vec<Cargo> {
        let tiles: Vec<Tile> = stops
            .iter()
            .filter_map(|&id| self.station(id).map(|s| s.tile))
            .collect();
        Cargo::ALL
            .into_iter()
            .filter(|&c| {
                tiles.iter().enumerate().any(|(i, &a)| {
                    self.supplies_cargo(a, c)
                        && tiles
                            .iter()
                            .enumerate()
                            .any(|(j, &b)| i != j && self.accepts_cargo(b, c))
                })
            })
            .collect()
    }

    /// A name for a truck stop: the industry it serves, if any, else its town.
    pub(super) fn truck_stop_name(&self, t: Tile) -> String {
        let base = match self
            .industries
            .iter()
            .find(|i| i.near(t, self.catchment_reach()))
        {
            Some(i) => format!("{} YARD", i.name),
            None => match self.nearest_town(t) {
                Some((id, _)) => format!("{} FREIGHT", self.towns[id as usize].name),
                None => "FREIGHT".to_string(),
            },
        };
        let mut name = base.clone();
        let mut k = 2;
        while self.stations.iter().any(|s| s.name == name) {
            name = format!("{base} {k}");
            k += 1;
        }
        name
    }

    /// Hands a day's output of industry `i` to the served truck stops that
    /// reach it, shared by rating; the better the best rating, the more of it
    /// is taken.
    pub(super) fn hand_out_cargo(&mut self, i: usize, tonnes: u32) {
        let Some(c) = self.industries[i].kind.produces() else {
            return;
        };
        let served = self.served_stations();
        let covering: Vec<(usize, u32)> = self
            .stations
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.kind == StationKind::Truck
                    && served.contains(&s.id)
                    && self.industries[i].near(s.tile, self.catchment_reach())
            })
            .map(|(k, s)| (k, s.rating as u32))
            .collect();
        let Some(best) = covering.iter().map(|c| c.1).max() else {
            return;
        };
        let total: u32 = covering.iter().map(|c| c.1).sum::<u32>().max(1);
        let moved = (tonnes * best).div_ceil(100).min(tonnes);
        let mut left = moved;
        for (n, &(k, r)) in covering.iter().enumerate() {
            let share = if n + 1 == covering.len() {
                left
            } else {
                (moved * r / total).min(left)
            };
            left -= share;
            self.stations[k].cargo[c.index()] += share;
        }
        self.industries[i].transported_month += moved;
    }

    /// Daily for truck stops: cargo piling up beyond patience goes elsewhere.
    pub(super) fn spoil_cargo(&mut self) {
        for s in self
            .stations
            .iter_mut()
            .filter(|s| s.kind == StationKind::Truck)
        {
            let total: u32 = s.cargo.iter().sum();
            if total > CARGO_PATIENCE {
                for c in &mut s.cargo {
                    *c -= (*c * (total - CARGO_PATIENCE) / total).div_ceil(10).min(*c);
                }
            }
        }
    }

    /// Cargo arriving near tile `t`: the nearest industry that takes it gets it.
    fn deliver(&mut self, t: Tile, c: Cargo, tonnes: u32) {
        let d2 = |p: [f32; 2]| (p[0] - t.0 as f32).powi(2) + (p[1] - t.1 as f32).powi(2);
        let Some(k) = self
            .industries
            .iter()
            .enumerate()
            .filter(|(_, i)| i.kind.accepts().contains(&c) && i.near(t, self.catchment_reach()))
            .min_by(|a, b| d2(a.1.center()).total_cmp(&d2(b.1.center())))
            .map(|(k, _)| k)
        else {
            return;
        };
        let ind = &mut self.industries[k];
        ind.received_month += tonnes;
        match ind.kind {
            IndustryKind::Smelter | IndustryKind::Factory => ind.stock += tonnes,
            IndustryKind::Depot => {
                if let Some(town) = ind.town {
                    self.towns[town as usize].supplied_month += tonnes;
                }
            }
            _ => {}
        }
    }

    /// A truck at a stop: cargo from elsewhere is delivered and paid for if
    /// something here takes it; then it loads what is waiting.
    pub(super) fn arrive_truck(&mut self, i: usize) {
        let today = self.day();
        let (owner, sid, c) = {
            let v = &self.vehicles[i];
            (v.owner, v.target(), v.freight.expect("a truck"))
        };
        let Some(st) = self.station(sid) else {
            let v = &mut self.vehicles[i];
            v.next = (v.next + 1) % v.route.len();
            v.state = State::Loading(0);
            return;
        };
        let here = st.tile;
        let mut income: Money = 0;
        let mut delivered = 0;
        if self.accepts_cargo(here, c) {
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
                income +=
                    self.delivery_pay(Carries::Cargo(c), dist, today - l.day) * l.count as Money;
                delivered += l.count;
                false
            });
            let v = &mut self.vehicles[i];
            v.cargo = cargo;
            v.profit_this_year += income;
        }
        if delivered > 0 {
            self.deliver(here, c, delivered);
        }
        let room = {
            let v = &self.vehicles[i];
            v.capacity - v.passengers()
        };
        let st = self.station_mut(sid).expect("exists");
        st.delivered_month += delivered;
        let mut loaded = 0;
        if st.owner == owner && st.kind == StationKind::Truck {
            loaded = room.min(st.cargo[c.index()]);
            st.cargo[c.index()] -= loaded;
            st.boarded_month += loaded;
            st.last_pickup = Some(today);
        }
        let v = &mut self.vehicles[i];
        if loaded > 0 {
            match v.cargo.iter_mut().find(|l| l.from == sid && l.day == today) {
                Some(l) => l.count += loaded,
                None => v.cargo.push(Load {
                    from: sid,
                    count: loaded,
                    day: today,
                }),
            }
        }
        v.state = State::Loading(super::economy::BUS_DWELL);
        if income > 0 {
            self.company_mut(owner).book(Category::Income, income);
            self.events.push(super::Event::Income {
                company: owner,
                tile: here,
                amount: income,
            });
        }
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

    /// A farm and a mine at one end of a road, a depot and a smelter at the
    /// other, with a truck stop at each end.
    fn yard() -> (World, Sim, StationId, StationId) {
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 0);
        s.industries.clear();
        s.houses.clear();
        s.roads = crate::sim::roads::Roads::new(w.size);
        s.after_load();
        s.add_industry(IndustryKind::Farm, (10, 12));
        s.add_industry(IndustryKind::Mine, (14, 12));
        s.add_industry(IndustryKind::Depot, (40, 12));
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
        let (a, b) = (s.stations[0].id, s.stations[1].id);
        (w, s, a, b)
    }

    #[test]
    fn trucks_carry_food_to_the_depot_and_ore_to_the_smelter() {
        let (w, mut s, a, b) = yard();
        assert_eq!(s.station(a).unwrap().kind, StationKind::Truck);
        assert!(s.station(a).unwrap().name.ends_with("YARD"));
        assert_eq!(s.route_cargoes(&[a, b]), vec![Cargo::Food, Cargo::Ore]);
        let food = Command::BuyTruck {
            route: RouteSpec::Stops(vec![a, b]),
            cargo: Cargo::Food,
        };
        assert_eq!(
            s.apply(&w, PLAYER, &food),
            Ok(crate::sim::economy::TRUCK_PRICE)
        );
        let ore = Command::BuyTruck {
            route: RouteSpec::Stops(vec![a, b]),
            cargo: Cargo::Ore,
        };
        s.apply(&w, PLAYER, &ore).unwrap();
        let steel = Command::BuyTruck {
            route: RouteSpec::Stops(vec![a, b]),
            cargo: Cargo::Steel,
        };
        assert!(
            s.quote(&w, PLAYER, &steel).is_err(),
            "nothing makes steel here"
        );
        let bus = Command::BuyBus {
            route: RouteSpec::Stops(vec![a, b]),
        };
        assert_eq!(
            s.quote(&w, PLAYER, &bus).unwrap_err().reason,
            "BUSES NEED BUS STOPS"
        );
        for _ in 0..45 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        let depot = s
            .industries
            .iter()
            .find(|i| i.kind == IndustryKind::Depot)
            .unwrap();
        let smelter = s
            .industries
            .iter()
            .find(|i| i.kind == IndustryKind::Smelter)
            .unwrap();
        assert!(
            depot.received_month + depot.received_last_month > 0,
            "food arrived"
        );
        assert!(
            smelter.received_month + smelter.received_last_month > 0,
            "ore arrived"
        );
        assert!(
            smelter.produced_month + smelter.produced_last_month > 0,
            "and became steel"
        );
        let farm = &s.industries[0];
        assert!(farm.transported_month + farm.transported_last_month > 0);
        assert!(s.company(PLAYER).ledger.this_year[Category::Income as usize] > 0);
        assert!(s.vehicles.iter().all(|v| v.name.starts_with("TRUCK")));
    }
}
