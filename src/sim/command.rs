//! Commands: the only way anything changes the world. The player's mouse, the
//! built-in rivals and external AI agents all go through `Sim::apply`, with the
//! same rules and prices. `Sim::quote` answers "what would this cost, and is it
//! allowed?" without changing anything, for previews.

use super::Sim;
use super::company::{Category, CompanyId};
use super::economy::*;
use super::industry::Cargo;
use super::roads::{Dir, Owner, Tile};
use super::routes::{RouteId, RouteSpec};
use super::stations::{START_RATING, Station, StationId, StationKind, straight};
use super::vehicles::{VehicleId, VehicleKind};
use crate::world::World;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// Road along a run of adjacent tiles, joining each to the next. Tiles that
    /// already have road are reused for free.
    BuildRoad { path: Vec<Tile> },
    /// Removes the company's own road from these tiles (others, and tiles with
    /// a stop on them, are skipped).
    RemoveRoad { tiles: Vec<Tile> },
    /// A bus stop on a straight road tile.
    BuildStation { tile: Tile },
    /// A truck stop on a straight road tile: it collects cargo from industry
    /// within reach, and delivers cargo to industry that takes it.
    BuildTruckStop { tile: Tile },
    /// Removes one of the company's stops.
    RemoveStation { station: StationId },
    /// Knocks down a house to make room. Its people leave town, and the public
    /// thinks less of the company.
    DemolishHouse { tile: Tile },
    /// A new bus on a route: a route id, or a list of stops (the route with
    /// those stops, made if new). It drives the stops in order, round and round.
    BuyBus { route: RouteSpec },
    /// A new truck carrying `cargo` on a route of truck stops.
    BuyTruck { route: RouteSpec, cargo: Cargo },
    /// Sells a bus or truck for part of its price; what it carries is lost.
    SellBus { vehicle: VehicleId },
    /// Moves a bus to another route (an id, or a list of stops).
    SetRoute {
        vehicle: VehicleId,
        route: RouteSpec,
    },
    /// A new route with no vehicles yet.
    CreateRoute { stops: Vec<StationId> },
    /// New stops for a route and every vehicle on it.
    EditRoute {
        route: RouteId,
        stops: Vec<StationId>,
    },
    /// Removes a route that has no vehicles left.
    DeleteRoute { route: RouteId },
}

impl Command {
    /// The ledger category the command's cost is booked under.
    fn category(&self) -> Category {
        match self {
            Command::BuildRoad { .. }
            | Command::RemoveRoad { .. }
            | Command::BuildStation { .. }
            | Command::BuildTruckStop { .. }
            | Command::RemoveStation { .. }
            | Command::DemolishHouse { .. } => Category::Construction,
            Command::BuyBus { .. }
            | Command::BuyTruck { .. }
            | Command::SellBus { .. }
            | Command::SetRoute { .. }
            | Command::CreateRoute { .. }
            | Command::EditRoute { .. }
            | Command::DeleteRoute { .. } => Category::Vehicles,
        }
    }
}

/// Why a command can't be carried out, and where (if a tile is to blame).
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub reason: String,
    pub tile: Option<Tile>,
}

impl Refusal {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            tile: None,
        }
    }

    fn at(reason: impl Into<String>, tile: Tile) -> Self {
        Self {
            reason: reason.into(),
            tile: Some(tile),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.tile {
            Some((x, z)) => write!(f, "{} AT {x},{z}", self.reason),
            None => write!(f, "{}", self.reason),
        }
    }
}

impl Sim {
    /// The kind of stop a route is made of (its first stop's).
    pub fn stops_kind(&self, stops: &[StationId]) -> Option<StationKind> {
        stops
            .first()
            .and_then(|&id| self.station(id))
            .map(|s| s.kind)
    }

    /// Whether these vehicles can drive these stops: buses need bus stops and
    /// trucks truck stops.
    fn fits_vehicles<'a>(
        &self,
        stops: &[StationId],
        vehicles: impl IntoIterator<Item = &'a super::vehicles::Vehicle>,
    ) -> Result<(), String> {
        let kind = self.stops_kind(stops);
        for v in vehicles {
            match (v.freight.is_some(), kind) {
                (true, Some(StationKind::Bus)) => {
                    return Err(format!("{} NEEDS TRUCK STOPS", v.name));
                }
                (false, Some(StationKind::Truck)) => {
                    return Err(format!("{} NEEDS BUS STOPS", v.name));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// What it costs to put road on one tile (0 if it already has road).
    pub fn road_tile_cost(&self, world: &World, t: Tile) -> Result<Money, Refusal> {
        if !world.contains(t.0 as i64, t.1 as i64) {
            return Err(Refusal::at("OUTSIDE THE WORLD", t));
        }
        if self.roads.has(t) {
            return Ok(0);
        }
        if world.tile_is_wet(t.0, t.1) {
            return Err(Refusal::at("WATER", t));
        }
        if self.house_at(t).is_some() || self.industry_at(t).is_some() {
            return Err(Refusal::at("BUILDING IN THE WAY", t));
        }
        let slope = world.tile_slope(t.0, t.1);
        if slope > ROAD_MAX_SLOPE {
            return Err(Refusal::at("TOO STEEP", t));
        }
        Ok(self.price(Price::RoadTile)
            + (slope * self.price(Price::RoadSlope) as f32).round() as Money)
    }

    /// The cost of a command for a company (negative for income), or why it is refused.
    pub fn quote(
        &self,
        world: &World,
        company: CompanyId,
        cmd: &Command,
    ) -> Result<Money, Refusal> {
        let me = self
            .companies
            .get(company as usize)
            .ok_or_else(|| Refusal::new("NO SUCH COMPANY"))?;
        if me.bankrupt {
            return Err(Refusal::new("BANKRUPT"));
        }
        match cmd {
            Command::BuildRoad { path } => {
                if path.is_empty() {
                    return Err(Refusal::new("EMPTY ROAD"));
                }
                if let Some(w) = path.windows(2).find(|w| Dir::between(w[0], w[1]).is_none()) {
                    return Err(Refusal::at("ROAD TILES MUST BE ADJACENT", w[1]));
                }
                let mut cost = 0;
                for &t in path {
                    cost += self.road_tile_cost(world, t)?;
                }
                Ok(cost)
            }
            Command::RemoveRoad { tiles } => {
                let mut count = 0;
                let mut last_refusal = None;
                for &t in tiles {
                    if self.station_at(t).is_some() {
                        last_refusal = Some(Refusal::at("REMOVE THE STOP FIRST", t));
                        continue;
                    }
                    match self.roads.owner(t) {
                        Some(Owner::Company(id)) if id == company => count += 1,
                        Some(Owner::Town) => last_refusal = Some(Refusal::at("TOWN ROAD", t)),
                        Some(Owner::Company(id)) => {
                            last_refusal = Some(Refusal::at(
                                format!("OWNED BY {}", self.company(id).name),
                                t,
                            ))
                        }
                        None => {}
                    }
                }
                if count == 0 {
                    return Err(last_refusal.unwrap_or_else(|| Refusal::new("NO ROAD HERE")));
                }
                Ok(self.price(Price::RoadRemove) * count)
            }
            Command::BuildStation { tile } | Command::BuildTruckStop { tile } => {
                let t = *tile;
                if !world.contains(t.0 as i64, t.1 as i64) {
                    return Err(Refusal::at("OUTSIDE THE WORLD", t));
                }
                if !self.roads.has(t) {
                    return Err(Refusal::at("STOPS GO ON ROADS", t));
                }
                if self.station_at(t).is_some() {
                    return Err(Refusal::at("ALREADY A STOP HERE", t));
                }
                if !straight(self.roads.links(t)) {
                    return Err(Refusal::at("NEEDS A STRAIGHT ROAD", t));
                }
                Ok(self.price(Price::Stop(match cmd {
                    Command::BuildTruckStop { .. } => StationKind::Truck,
                    _ => StationKind::Bus,
                })))
            }
            Command::RemoveStation { station } => match self.station(*station) {
                Some(s) if s.owner == company => {
                    if self.vehicles_calling_at(*station) > 0 {
                        return Err(Refusal::at("VEHICLES STILL CALL HERE", s.tile));
                    }
                    Ok(self.price(Price::StopRemove))
                }
                Some(s) => Err(Refusal::at("NOT YOUR STOP", s.tile)),
                None => Err(Refusal::new("NO SUCH STOP")),
            },
            Command::DemolishHouse { tile } => match self.house_at(*tile) {
                Some(h) => Ok(self.demolish_cost(h.population)),
                None => Err(Refusal::at("NO HOUSE HERE", *tile)),
            },
            Command::BuyBus { route } => {
                let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
                self.check_route(company, &stops).map_err(Refusal::new)?;
                if self.stops_kind(&stops) != Some(StationKind::Bus) {
                    return Err(Refusal::new("BUSES NEED BUS STOPS"));
                }
                Ok(self.price(Price::Vehicle(VehicleKind::Bus)))
            }
            Command::BuyTruck { route, cargo } => {
                let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
                self.check_route(company, &stops).map_err(Refusal::new)?;
                if self.stops_kind(&stops) != Some(StationKind::Truck) {
                    return Err(Refusal::new("TRUCKS NEED TRUCK STOPS"));
                }
                if !self.route_cargoes(&stops).contains(cargo) {
                    return Err(Refusal::new(format!(
                        "NO STOP ON THIS ROUTE BOTH GETS AND TAKES {}",
                        cargo.name()
                    )));
                }
                Ok(self.price(Price::Vehicle(VehicleKind::Truck)))
            }
            Command::SellBus { vehicle } => match self.vehicle(*vehicle) {
                Some(v) if v.owner == company => {
                    Ok(-self.price(Price::Vehicle(v.kind())) * BUS_RESALE_PCT / 100)
                }
                Some(_) => Err(Refusal::new("NOT YOUR BUS")),
                None => Err(Refusal::new("NO SUCH BUS")),
            },
            Command::SetRoute { vehicle, route } => match self.vehicle(*vehicle) {
                Some(v) if v.owner == company => {
                    let stops = self.spec_stops(company, route).map_err(Refusal::new)?;
                    self.check_route(company, &stops).map_err(Refusal::new)?;
                    self.fits_vehicles(&stops, [v]).map_err(Refusal::new)?;
                    Ok(0)
                }
                Some(_) => Err(Refusal::new("NOT YOUR BUS")),
                None => Err(Refusal::new("NO SUCH BUS")),
            },
            Command::CreateRoute { stops } => {
                self.check_route(company, stops).map_err(Refusal::new)?;
                Ok(0)
            }
            Command::EditRoute { route, stops } => {
                self.spec_stops(company, &RouteSpec::Id(*route))
                    .map_err(Refusal::new)?;
                self.check_route(company, stops).map_err(Refusal::new)?;
                self.fits_vehicles(stops, self.vehicles_on(*route))
                    .map_err(Refusal::new)?;
                Ok(0)
            }
            Command::DeleteRoute { route } => {
                self.spec_stops(company, &RouteSpec::Id(*route))
                    .map_err(Refusal::new)?;
                if self.vehicles_on(*route).next().is_some() {
                    return Err(Refusal::new("SELL ITS VEHICLES FIRST"));
                }
                Ok(0)
            }
        }
    }

    /// Carries out a command for a company, paying for it. Returns what it cost.
    pub fn apply(
        &mut self,
        world: &World,
        company: CompanyId,
        cmd: &Command,
    ) -> Result<Money, Refusal> {
        let cost = self.quote(world, company, cmd)?;
        if cost > 0 && !self.company(company).can_afford(cost) {
            return Err(Refusal::new(format!("NEED {}", fmt_money(cost))));
        }
        match cmd {
            Command::BuildRoad { path } => {
                for &t in path {
                    self.roads.place(t, Owner::Company(company));
                }
                for w in path.windows(2) {
                    self.roads.link(w[0], w[1]);
                }
            }
            Command::RemoveRoad { tiles } => {
                for &t in tiles {
                    if self.roads.owner(t) == Some(Owner::Company(company))
                        && self.station_at(t).is_none()
                    {
                        self.roads.remove(t);
                    }
                }
            }
            Command::BuildStation { tile } | Command::BuildTruckStop { tile } => {
                let truck = matches!(cmd, Command::BuildTruckStop { .. });
                let (town, mut name) = self.station_name(*tile);
                if truck {
                    name = self.truck_stop_name(*tile);
                }
                let id = self.next_station_id;
                self.next_station_id += 1;
                self.stations.push(Station {
                    id,
                    owner: company,
                    tile: *tile,
                    name,
                    town,
                    waiting: 0,
                    rating: START_RATING,
                    last_pickup: None,
                    boarded_month: 0,
                    boarded_last_month: 0,
                    delivered_month: 0,
                    delivered_last_month: 0,
                    kind: if truck {
                        StationKind::Truck
                    } else {
                        StationKind::Bus
                    },
                    cargo: [0; Cargo::COUNT],
                });
            }
            Command::RemoveStation { station } => {
                self.stations.retain(|s| s.id != *station);
                self.drop_stop_from_routes(*station);
            }
            Command::DemolishHouse { tile } => {
                let h = self.remove_house(*tile).expect("quoted");
                let c = self.company_mut(company);
                let before = c.opinion;
                c.opinion = c.opinion.saturating_sub(demolish_opinion(h.population));
                if before >= OPINION_LOW && c.opinion < OPINION_LOW {
                    let text = format!(
                        "{} RESIDENTS TURN AGAINST {}: FEWER WILL RIDE ITS BUSES",
                        self.towns[h.town as usize].name,
                        self.company(company).name
                    );
                    self.post(
                        super::news::NewsKind::Warning,
                        text,
                        Some(company),
                        Some(*tile),
                    );
                }
            }
            Command::BuyBus { .. } | Command::BuyTruck { .. } => {
                let (route, freight) = match cmd {
                    Command::BuyTruck { route, cargo } => (route, Some(*cargo)),
                    Command::BuyBus { route } => (route, None),
                    _ => unreachable!(),
                };
                let line = self.resolve_route(company, route);
                let opens = self.vehicles_on(line).next().is_none();
                self.spawn_vehicle(company, line, freight);
                if opens {
                    let stops = self.route(line).expect("resolved").stops.clone();
                    let tile = self.station(stops[0]).map(|s| s.tile);
                    let what = freight.map_or("A BUS", |c| c.name());
                    let text = format!(
                        "{} OPENS {} ROUTE: {}",
                        self.company(company).name,
                        if freight.is_some() {
                            format!("A {what}")
                        } else {
                            what.to_string()
                        },
                        self.route_summary(&stops)
                    );
                    self.post(super::news::NewsKind::Company, text, Some(company), tile);
                }
            }
            Command::SellBus { vehicle } => {
                self.vehicles.retain(|v| v.id != *vehicle);
            }
            Command::SetRoute { vehicle, route } => {
                let line = self.resolve_route(company, route);
                let stops = self.route(line).expect("resolved").stops.clone();
                if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == *vehicle) {
                    v.line = line;
                    v.route = stops;
                    v.next = 0;
                    v.state = super::vehicles::State::Lost(0); // re-plan next tick
                }
            }
            Command::CreateRoute { stops } => {
                self.new_route(company, stops.clone());
            }
            Command::EditRoute { route, stops } => {
                self.set_route_stops(*route, stops.clone());
            }
            Command::DeleteRoute { route } => {
                self.routes.retain(|r| r.id != *route);
            }
        }
        if cost != 0 {
            self.company_mut(company).book(cmd.category(), -cost);
        }
        self.changed();
        Ok(cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::company::PLAYER;
    use crate::sim::roads::l_path;

    fn flat() -> (World, Sim) {
        let w = World::flat(1, 1, 0);
        let s = Sim::new(&w, 1);
        (w, s)
    }

    #[test]
    fn building_road_costs_money_once_per_tile() {
        let (w, mut s) = flat();
        let path = l_path((2, 2), (6, 2));
        let cmd = Command::BuildRoad { path: path.clone() };
        let cost = s.quote(&w, PLAYER, &cmd).unwrap();
        assert_eq!(cost, 5 * ROAD_TILE);
        assert_eq!(s.apply(&w, PLAYER, &cmd), Ok(cost));
        assert_eq!(s.company(PLAYER).money, START_MONEY - cost);
        assert_eq!(
            s.company(PLAYER).ledger.this_year[Category::Construction as usize],
            -cost
        );
        assert!(s.roads.connects((3, 2), Dir::E) && s.roads.connects((3, 2), Dir::W));
        // Extending through existing road only pays for the new tiles.
        let more = Command::BuildRoad {
            path: l_path((4, 2), (4, 4)),
        };
        assert_eq!(s.quote(&w, PLAYER, &more), Ok(2 * ROAD_TILE));
    }

    #[test]
    fn roads_refuse_water_gaps_and_poverty() {
        let w = World::generate_with_id(1, 3, 0, 3); // 70% water
        let mut s = Sim::new(&w, 0);
        let wet = (0..64)
            .flat_map(|z| (0..64).map(move |x| (x, z)))
            .find(|&(x, z)| w.tile_is_wet(x, z))
            .unwrap();
        let r = s.quote(&w, PLAYER, &Command::BuildRoad { path: vec![wet] });
        assert_eq!(r.unwrap_err().tile, Some(wet));
        let (w, _) = flat();
        let gap = Command::BuildRoad {
            path: vec![(1, 1), (3, 1)],
        };
        assert!(s.quote(&w, PLAYER, &gap).is_err());
        s.company_mut(PLAYER).money = 100;
        let r = s.apply(&w, PLAYER, &Command::BuildRoad { path: vec![(1, 1)] });
        assert!(r.unwrap_err().reason.starts_with("NEED"));
    }

    #[test]
    fn only_your_own_road_can_be_removed() {
        let (w, mut s) = flat();
        s.apply(
            &w,
            1,
            &Command::BuildRoad {
                path: l_path((1, 1), (3, 1)),
            },
        )
        .unwrap();
        let theirs = Command::RemoveRoad {
            tiles: vec![(2, 1)],
        };
        assert!(
            s.quote(&w, PLAYER, &theirs)
                .unwrap_err()
                .reason
                .starts_with("OWNED BY")
        );
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((3, 1), (3, 3)),
            },
        )
        .unwrap();
        // A run across both: only the player's two new tiles go.
        let both = Command::RemoveRoad {
            tiles: l_path((1, 1), (3, 3)),
        };
        assert_eq!(s.apply(&w, PLAYER, &both), Ok(2 * ROAD_REMOVE));
        assert!(s.roads.has((3, 1)), "the rival's tile stays");
        assert!(!s.roads.has((3, 2)));
    }

    #[test]
    fn stops_need_a_straight_road_and_block_its_removal() {
        let (w, mut s) = flat();
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((1, 1), (5, 3)),
            },
        )
        .unwrap();
        let corner = Command::BuildStation { tile: (5, 1) };
        assert_eq!(
            s.quote(&w, PLAYER, &corner).unwrap_err().reason,
            "NEEDS A STRAIGHT ROAD"
        );
        let off = Command::BuildStation { tile: (1, 5) };
        assert_eq!(
            s.quote(&w, PLAYER, &off).unwrap_err().reason,
            "STOPS GO ON ROADS"
        );
        let ok = Command::BuildStation { tile: (3, 1) };
        assert_eq!(s.apply(&w, PLAYER, &ok), Ok(STATION));
        let id = s.station_at((3, 1)).unwrap().id;
        assert!(s.quote(&w, PLAYER, &ok).is_err(), "only one stop per tile");
        let dig = Command::RemoveRoad {
            tiles: vec![(3, 1)],
        };
        assert_eq!(
            s.quote(&w, PLAYER, &dig).unwrap_err().reason,
            "REMOVE THE STOP FIRST"
        );
        let theirs = Command::RemoveStation { station: id };
        assert!(s.quote(&w, 1, &theirs).is_err());
        assert_eq!(s.apply(&w, PLAYER, &theirs), Ok(STATION_REMOVE));
        assert!(s.stations.is_empty());
    }

    #[test]
    fn demolishing_houses_costs_money_people_and_goodwill() {
        let w = World::flat(1, 77, 1);
        let mut s = Sim::new(&w, 1);
        let h = s.houses[0].clone();
        let pop = s.towns[h.town as usize].population;
        let cmd = Command::DemolishHouse { tile: h.tile };
        assert_eq!(s.quote(&w, PLAYER, &cmd), Ok(s.demolish_cost(h.population)));
        s.apply(&w, PLAYER, &cmd).unwrap();
        assert!(s.house_at(h.tile).is_none());
        assert_eq!(
            s.towns[h.town as usize].population,
            pop - h.population as u32
        );
        assert_eq!(
            s.company(PLAYER).opinion,
            OPINION_START - demolish_opinion(h.population)
        );
        assert_eq!(
            s.quote(&w, PLAYER, &cmd).unwrap_err().reason,
            "NO HOUSE HERE"
        );
        assert!(s.road_tile_cost(&w, h.tile).is_ok(), "room for a road now");
        // Knock down enough and the public turns: news, and fewer riders.
        while s.company(PLAYER).opinion >= OPINION_LOW {
            let t = s.houses[0].tile;
            s.apply(&w, PLAYER, &Command::DemolishHouse { tile: t })
                .unwrap();
        }
        assert!(s.news.iter().any(|n| n.text.contains("TURN AGAINST")));
        assert!(ridership(s.company(PLAYER).opinion) < 1.0);
        assert_eq!(ridership(0), 0.25);
        // It recovers by a point a month.
        let before = s.company(PLAYER).opinion;
        for _ in 0..32 * crate::sim::TICKS_PER_DAY {
            s.step(&w);
        }
        assert_eq!(s.company(PLAYER).opinion, before + 1);
    }
}
