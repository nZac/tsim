//! Commands: the only way anything changes the world. The player's mouse, the
//! built-in rivals and external AI agents all go through `Sim::apply`, with the
//! same rules and prices. `Sim::quote` answers "what would this cost, and is it
//! allowed?" without changing anything, for previews.
//!
//! This file holds the command list and the shared checks (the company exists
//! and is solvent, it can afford the cost, the cost is booked). Each command's
//! rules live with its subsystem as a `quote_*` / `apply_*` pair: roads in
//! `roads.rs`, stops in `stations.rs`, houses in `towns.rs`, vehicles in
//! `vehicles.rs`, routes in `routes.rs`, track in `rail/build.rs`. A new
//! command is a variant here, one line in each match, and its handlers in its
//! subsystem.

use super::company::{Category, CompanyId};
use super::economy::{Money, fmt_money};
use super::industry::Cargo;
use super::rail::CarKind;
use super::rail::{Dir8, SignalKind, TrackKind};
use super::roads::Tile;
use super::routes::{RouteId, RouteSpec};
use super::stations::{PlatformSpec, StationId, StationKind};
use super::vehicles::{VehicleId, VehicleKind};
use super::{Layer, Sim};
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
    /// A new train on a route of rail stations: a locomotive and these cars
    /// (`"coach"` or `{"wagon": "ore"}`), standing at the route's first
    /// station, which needs a free platform long enough.
    BuyTrain {
        route: RouteSpec,
        cars: Vec<CarKind>,
    },
    /// A new tram on a route of road stops that stand on connected tram track:
    /// one car, standing at the route's first stop.
    BuyTram { route: RouteSpec },
    /// Picks which make of `kind` the company's next purchases are (see
    /// `VehicleKind::models`). Free.
    ChooseModel { kind: VehicleKind, model: u8 },
    /// Sells a bus, truck or train for part of its price; what it carries is lost.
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
    /// Track along a run of tiles, each a neighbour of the one before
    /// (diagonals count), turning at most 45 degrees per tile. Links that
    /// already exist are free. `kind` defaults to heavy rail. Tram track
    /// (`"tram"`) goes only along existing roads, orthogonally, with 90
    /// degree corners allowed.
    BuildTrack {
        path: Vec<Tile>,
        #[serde(default)]
        kind: TrackKind,
    },
    /// Removes the company's own track from these tiles (others are skipped).
    RemoveTrack { tiles: Vec<Tile> },
    /// A signal on `tile` for trains entering it heading `heading` (so on the
    /// link behind them). Replaces a signal of the other kind.
    PlaceSignal {
        tile: Tile,
        heading: Dir8,
        kind: SignalKind,
    },
    /// Takes away the signal at `(tile, heading)`.
    RemoveSignal { tile: Tile, heading: Dir8 },
    /// A rail station: platforms on runs of the company's plain straight
    /// track (each run from one end tile to the other, inclusive; all
    /// parallel and close together). With `station`, adds platforms to that
    /// rail station instead of making a new one. Taking a station away is
    /// `RemoveStation`; its tiles are locked against track edits meanwhile.
    BuildRailStation {
        runs: Vec<PlatformSpec>,
        #[serde(default)]
        station: Option<StationId>,
    },
    /// Turns "load until full" on or off at a route's `stop`th stop (from 0).
    SetWaitFull {
        route: RouteId,
        stop: usize,
        on: bool,
    },
}

impl Command {
    /// The layer the command changes.
    fn layer(&self) -> Layer {
        match self {
            Command::BuildRoad { .. } | Command::RemoveRoad { .. } => Layer::Roads,
            Command::BuildStation { .. }
            | Command::BuildTruckStop { .. }
            | Command::BuildRailStation { .. }
            | Command::RemoveStation { .. } => Layer::Stations,
            Command::DemolishHouse { .. } => Layer::Buildings,
            Command::BuyBus { .. }
            | Command::BuyTruck { .. }
            | Command::BuyTrain { .. }
            | Command::BuyTram { .. }
            | Command::ChooseModel { .. }
            | Command::SellBus { .. }
            | Command::SetRoute { .. }
            | Command::CreateRoute { .. }
            | Command::EditRoute { .. }
            | Command::DeleteRoute { .. }
            | Command::SetWaitFull { .. } => Layer::Routes,
            Command::BuildTrack { .. }
            | Command::RemoveTrack { .. }
            | Command::PlaceSignal { .. }
            | Command::RemoveSignal { .. } => Layer::Rail,
        }
    }

    /// The ledger category the command's cost is booked under.
    fn category(&self) -> Category {
        match self {
            Command::BuildRoad { .. }
            | Command::RemoveRoad { .. }
            | Command::BuildStation { .. }
            | Command::BuildTruckStop { .. }
            | Command::RemoveStation { .. }
            | Command::BuildRailStation { .. }
            | Command::DemolishHouse { .. }
            | Command::BuildTrack { .. }
            | Command::RemoveTrack { .. }
            | Command::PlaceSignal { .. }
            | Command::RemoveSignal { .. } => Category::Construction,
            Command::BuyBus { .. }
            | Command::BuyTruck { .. }
            | Command::BuyTrain { .. }
            | Command::BuyTram { .. }
            | Command::ChooseModel { .. }
            | Command::SellBus { .. }
            | Command::SetRoute { .. }
            | Command::CreateRoute { .. }
            | Command::EditRoute { .. }
            | Command::DeleteRoute { .. }
            | Command::SetWaitFull { .. } => Category::Vehicles,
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

    pub fn at(reason: impl Into<String>, tile: Tile) -> Self {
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
        self.command_permit(company, cmd)?;
        match cmd {
            Command::BuildRoad { path } => self.quote_build_road(world, path),
            Command::RemoveRoad { tiles } => self.quote_remove_road(company, tiles),
            Command::BuildStation { tile } => self.quote_build_stop(world, StationKind::Bus, *tile),
            Command::BuildTruckStop { tile } => {
                self.quote_build_stop(world, StationKind::Truck, *tile)
            }
            Command::BuildRailStation { runs, station } => {
                self.quote_build_rail_station(world, company, runs, *station)
            }
            Command::RemoveStation { station } => self.quote_remove_stop(company, *station),
            Command::DemolishHouse { tile } => self.quote_demolish(company, *tile),
            Command::BuyBus { route } => self.quote_buy(company, VehicleKind::Bus, route, None),
            Command::BuyTruck { route, cargo } => {
                self.quote_buy(company, VehicleKind::Truck, route, Some(*cargo))
            }
            Command::BuyTrain { route, cars } => self.quote_buy_train(company, route, cars),
            Command::BuyTram { route } => self.quote_buy_tram(company, route),
            Command::ChooseModel { kind, model } => self.quote_choose_model(*kind, *model),
            Command::SellBus { vehicle } => self.quote_sell(company, *vehicle),
            Command::SetRoute { vehicle, route } => self.quote_set_route(company, *vehicle, route),
            Command::CreateRoute { stops } => self.quote_create_route(company, stops),
            Command::EditRoute { route, stops } => self.quote_edit_route(company, *route, stops),
            Command::DeleteRoute { route } => self.quote_delete_route(company, *route),
            Command::SetWaitFull { route, stop, .. } => {
                self.quote_set_wait_full(company, *route, *stop)
            }
            Command::BuildTrack { path, kind } => {
                self.quote_build_track(world, company, *kind, path)
            }
            Command::RemoveTrack { tiles } => self.quote_remove_track(company, tiles),
            Command::PlaceSignal {
                tile,
                heading,
                kind,
            } => self.quote_place_signal(company, *tile, *heading, *kind),
            Command::RemoveSignal { tile, heading } => {
                self.quote_remove_signal(company, *tile, *heading)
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
        let acts = self.command_acts(cmd);
        match cmd {
            Command::BuildRoad { path } => self.apply_build_road(company, path),
            Command::RemoveRoad { tiles } => self.apply_remove_road(company, tiles),
            Command::BuildStation { tile } => {
                self.apply_build_stop(company, StationKind::Bus, *tile)
            }
            Command::BuildTruckStop { tile } => {
                self.apply_build_stop(company, StationKind::Truck, *tile)
            }
            Command::BuildRailStation { runs, station } => {
                self.apply_build_rail_station(world, company, runs, *station)
            }
            Command::RemoveStation { station } => self.apply_remove_stop(*station),
            Command::DemolishHouse { tile } => self.apply_demolish(company, *tile),
            Command::BuyBus { route } => self.apply_buy(company, VehicleKind::Bus, route, None),
            Command::BuyTruck { route, cargo } => {
                self.apply_buy(company, VehicleKind::Truck, route, Some(*cargo))
            }
            Command::BuyTrain { route, cars } => self.apply_buy_train(company, route, cars),
            Command::BuyTram { route } => self.apply_buy_tram(company, route),
            Command::ChooseModel { kind, model } => self.apply_choose_model(company, *kind, *model),
            Command::SellBus { vehicle } => self.apply_sell(*vehicle),
            Command::SetRoute { vehicle, route } => self.apply_set_route(company, *vehicle, route),
            Command::CreateRoute { stops } => self.apply_create_route(company, stops),
            Command::EditRoute { route, stops } => self.apply_edit_route(*route, stops),
            Command::DeleteRoute { route } => self.apply_delete_route(*route),
            Command::SetWaitFull { route, stop, on } => {
                self.apply_set_wait_full(*route, *stop, *on)
            }
            Command::BuildTrack { path, kind } => self.apply_build_track(company, *kind, path),
            Command::RemoveTrack { tiles } => self.apply_remove_track(company, tiles),
            Command::PlaceSignal {
                tile,
                heading,
                kind,
            } => self.rail.set_signal((*tile, *heading), *kind),
            Command::RemoveSignal { tile, heading } => self.rail.clear_signal((*tile, *heading)),
        }
        if cost != 0 {
            self.company_mut(company).book(cmd.category(), -cost);
        }
        for (t, act) in acts {
            self.authority_record(company, t, act);
        }
        self.changed_layer(cmd.layer());
        if matches!(cmd, Command::RemoveStation { .. }) {
            // Routes lose the stop too.
            self.changed_layer(Layer::Routes);
        }
        Ok(cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::company::PLAYER;
    use crate::sim::economy::*;
    use crate::sim::roads::{Dir, l_path};

    fn flat() -> (World, Sim) {
        let w = World::flat(1, 1, 0);
        let s = Sim::new(&w, 1);
        (w, s)
    }

    #[test]
    fn commands_bump_only_their_layer() {
        let (w, mut s) = flat();
        let before = s.versions.clone();
        let v = s.version;
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path((2, 2), (6, 2)),
            },
        )
        .unwrap();
        assert!(s.versions.roads > before.roads && s.version > v);
        assert_eq!(s.version, s.versions.roads);
        assert_eq!(
            (s.versions.buildings, s.versions.stations),
            (before.buildings, before.stations)
        );
    }

    #[test]
    fn building_road_costs_money_once_per_tile() {
        let (w, mut s) = flat();
        let path = l_path((2, 2), (6, 2));
        let cmd = Command::BuildRoad { path: path.clone() };
        let cost = s.quote(&w, PLAYER, &cmd).unwrap();
        // A level 6 m tile: $45,000 a km is $270.
        assert_eq!(cost, 5 * 270);
        assert_eq!(s.price(Price::RoadTile), ROAD_PER_KM * 6 / 1000);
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
        assert_eq!(s.quote(&w, PLAYER, &more), Ok(2 * 270));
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
        assert_eq!(
            s.apply(&w, PLAYER, &both),
            Ok(2 * ROAD_REMOVE_PER_KM * 6 / 1000)
        );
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
        // Residents and workers both count; the town council adds its fine.
        let people = h.people() as u16;
        let fine = s.demolition_fine(PLAYER, &h);
        assert_eq!(
            s.quote(&w, PLAYER, &cmd),
            Ok(s.demolish_cost(people) + fine)
        );
        s.apply(&w, PLAYER, &cmd).unwrap();
        assert!(s.house_at(h.tile).is_none());
        assert_eq!(
            s.towns[h.town as usize].population,
            pop - h.population as u32
        );
        assert_eq!(
            s.company(PLAYER).opinion,
            OPINION_START - demolish_opinion(people)
        );
        assert_eq!(
            s.quote(&w, PLAYER, &cmd).unwrap_err().reason,
            "NO HOUSE HERE"
        );
        assert!(s.road_tile_cost(&w, h.tile).is_ok(), "room for a road now");
        // Knock down enough and the public turns: news, and fewer riders.
        // (Councils refuse after a few in one town, so spread them around.)
        while s.company(PLAYER).opinion >= OPINION_LOW {
            let t = s
                .houses
                .iter()
                .map(|h| h.tile)
                .find(|&t| {
                    s.quote(&w, PLAYER, &Command::DemolishHouse { tile: t })
                        .is_ok()
                })
                .expect("somewhere still lets us demolish");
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
