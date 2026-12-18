//! The agent protocol: how a program (such as Claude) plays a company.
//!
//! One JSON object per line in, one per line out. The agent sees what a player
//! could see (the map, every town and stop, its own books, rivals' totals) and
//! acts through the same commands the player's tools use. See
//! docs/ai/agent-protocol.md.

use crate::sim::command::{Command, Refusal};
use crate::sim::company::{Category, CompanyId};
use crate::sim::economy::*;
use crate::sim::news::News;
use crate::sim::roads::{Owner, Tile};
use crate::sim::vehicles::{State, find_path};
use crate::sim::{Sim, TICKS_PER_DAY};
use crate::world::World;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The largest map window one request may ask for.
pub const MAX_MAP: u32 = 128;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Everything about the game state that matters for decisions.
    Observe,
    /// An ASCII picture of part of the map (whole map if it fits).
    Map {
        #[serde(default)]
        x: u32,
        #[serde(default)]
        z: u32,
        #[serde(default)]
        w: Option<u32>,
        #[serde(default)]
        h: Option<u32>,
    },
    /// What a command would cost, or why it can't be done. Changes nothing.
    Quote { command: Command },
    /// Carries out a command.
    Do { command: Command },
    /// A buildable road between two tiles, with its price (not built).
    PlanRoad { from: Tile, to: Tile },
    /// Whether buses could drive between two tiles now, and how far.
    Route { from: Tile, to: Tile },
    /// News after the item with this id (0 for all that is kept).
    News {
        #[serde(default)]
        since: u32,
    },
    /// Lets time pass (headless: runs the sim; live: answers when it has passed).
    Wait { days: u32 },
    /// The list of requests and commands.
    Help,
}

/// A reply: `ok` plus either the data or an error.
#[derive(Debug, Serialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl Reply {
    pub fn ok(data: Value) -> Self {
        Self {
            ok: true,
            error: None,
            data: Some(data),
        }
    }

    pub fn err(e: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(e.into()),
            data: None,
        }
    }

    fn refused(r: Refusal) -> Self {
        let mut reply = Self::err(r.reason.clone());
        reply.data = r.tile.map(|t| json!({ "tile": t }));
        reply
    }

    pub fn line(&self) -> String {
        serde_json::to_string(self)
            .unwrap_or_else(|e| format!("{{\"ok\":false,\"error\":\"{e}\"}}"))
    }
}

/// What to do about a request that needs time to pass.
pub enum Outcome {
    Now(Reply),
    /// Answer once the sim reaches this tick.
    WaitUntil(u64),
}

/// Parses one line and handles it for `company`.
pub fn handle_line(sim: &mut Sim, world: &World, company: CompanyId, line: &str) -> Outcome {
    match serde_json::from_str::<Request>(line) {
        Ok(req) => handle(sim, world, company, req),
        Err(e) => Outcome::Now(Reply::err(format!(
            "bad request: {e}. Send {{\"op\":\"help\"}}"
        ))),
    }
}

pub fn handle(sim: &mut Sim, world: &World, company: CompanyId, req: Request) -> Outcome {
    let reply = match req {
        Request::Observe => Reply::ok(observe(sim, company)),
        Request::Map { x, z, w, h } => {
            let w = w.unwrap_or(sim.size).min(MAX_MAP);
            let h = h.unwrap_or(sim.size).min(MAX_MAP);
            Reply::ok(json!({ "map": map(sim, world, company, x, z, w, h), "legend": LEGEND }))
        }
        Request::Quote { command } => match sim.quote(world, company, &command) {
            Ok(cost) => Reply::ok(json!({ "cost": cost, "money": sim.company(company).money })),
            Err(r) => Reply::refused(r),
        },
        Request::Do { command } => {
            let vehicles = sim.next_vehicle_id;
            let stations = sim.next_station_id;
            match sim.apply(world, company, &command) {
                Ok(cost) => {
                    let mut data = json!({ "cost": cost, "money": sim.company(company).money });
                    // Report the id of anything made.
                    if sim.next_station_id != stations {
                        data["station"] = json!(stations);
                    }
                    if sim.next_vehicle_id != vehicles {
                        data["vehicle"] = json!(vehicles);
                    }
                    Reply::ok(data)
                }
                Err(r) => Reply::refused(r),
            }
        }
        Request::PlanRoad { from, to } => match sim.plan_road(world, from, to) {
            Some(path) => {
                let new = path.iter().filter(|&&t| !sim.roads.has(t)).count();
                let cmd = Command::BuildRoad { path: path.clone() };
                let cost = sim.quote(world, company, &cmd);
                let mut data = json!({ "path": path, "tiles": path.len(), "new_tiles": new });
                match cost {
                    Ok(c) => data["cost"] = json!(c),
                    Err(r) => data["refused"] = json!(r.to_string()),
                }
                Reply::ok(data)
            }
            None => Reply::err("NO BUILDABLE WAY BETWEEN THEM"),
        },
        Request::Route { from, to } => match find_path(sim, from, to) {
            Some(p) => Reply::ok(json!({ "connected": true, "tiles": p.len() })),
            None => Reply::ok(json!({ "connected": false })),
        },
        Request::News { since } => {
            let items: Vec<&News> = sim.news.iter().filter(|n| n.id > since).collect();
            Reply::ok(json!({ "news": items.iter().map(|n| news_json(n)).collect::<Vec<_>>() }))
        }
        Request::Wait { days } => {
            let days = days.clamp(1, 365) as u64;
            return Outcome::WaitUntil(sim.tick + days * TICKS_PER_DAY);
        }
        Request::Help => Reply::ok(help()),
    };
    Outcome::Now(reply)
}

fn news_json(n: &News) -> Value {
    json!({
        "id": n.id,
        "date": crate::sim::calendar::Date::from_day(n.day).label(),
        "kind": n.kind,
        "text": n.text,
        "company": n.company,
        "tile": n.tile,
    })
}

/// The game state from one company's point of view.
pub fn observe(sim: &Sim, me: CompanyId) -> Value {
    let c = sim.company(me);
    let cat = |l: &[Money; crate::sim::company::Category::COUNT]| {
        json!({
            "income": l[Category::Income as usize],
            "running": l[Category::Running as usize],
            "property": l[Category::Property as usize],
            "construction": l[Category::Construction as usize],
            "vehicles": l[Category::Vehicles as usize],
        })
    };
    let towns: Vec<Value> = sim
        .towns
        .iter()
        .map(|t| {
            let stops = |mine: bool| {
                sim.stations
                    .iter()
                    .filter(|s| s.town == Some(t.id) && (s.owner == me) == mine)
                    .count()
            };
            json!({
                "id": t.id,
                "name": t.name,
                "center": t.center,
                "radius": t.radius,
                "population": t.population,
                "boarded_last_month": t.boarded_last_month,
                "my_stops": stops(true),
                "rival_stops": stops(false),
            })
        })
        .collect();
    let stations: Vec<Value> = sim
        .stations
        .iter()
        .map(|s| {
            if s.owner == me {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "kind": s.kind,
                    "tile": s.tile,
                    "town": s.town,
                    "waiting": s.waiting,
                    "cargo_waiting": crate::sim::industry::Cargo::ALL
                        .iter()
                        .filter(|c| s.cargo[c.index()] > 0)
                        .map(|c| (c.name().to_lowercase(), s.cargo[c.index()]))
                        .collect::<std::collections::BTreeMap<_, _>>(),
                    "gets": crate::sim::industry::Cargo::ALL
                        .iter()
                        .filter(|&&c| sim.supplies_cargo(s.tile, c))
                        .collect::<Vec<_>>(),
                    "takes": crate::sim::industry::Cargo::ALL
                        .iter()
                        .filter(|&&c| sim.accepts_cargo(s.tile, c))
                        .collect::<Vec<_>>(),
                    "rating": s.rating,
                    "covers": sim.catchment_population(s.tile),
                    "buses": sim.vehicles_calling_at(s.id),
                    "boarded_last_month": s.boarded_last_month,
                    "arrived_last_month": s.delivered_last_month,
                })
            } else {
                json!({ "id": s.id, "owner": s.owner, "name": s.name, "kind": s.kind, "tile": s.tile, "town": s.town })
            }
        })
        .collect();
    let (mine, theirs): (Vec<_>, Vec<_>) = sim
        .stations
        .iter()
        .zip(stations)
        .partition(|(s, _)| s.owner == me);
    let vehicles: Vec<Value> = sim
        .vehicles
        .iter()
        .filter(|v| v.owner == me)
        .map(|v| {
            let state = match v.state {
                State::Driving => "driving",
                State::Loading(_) | State::Waiting => "loading",
                State::Lost(_) => "no_road",
            };
            json!({
                "id": v.id,
                "name": v.name,
                "route": v.line,
                "stops": v.route,
                "model": v.make().name,
                "broken_down": v.breakdown > 0,
                "heading_to": v.target(),
                "state": state,
                "tile": sim.vehicle_tile(v),
                "carries": v.freight.map_or("passengers".to_string(), |c| c.name().to_lowercase()),
                "load": v.passengers(),
                "passengers": v.passengers(),
                "capacity": v.capacity,
                "profit_this_year": v.profit_this_year,
                "profit_last_year": v.profit_last_year,
            })
        })
        .collect();
    let routes: Vec<Value> = sim
        .routes
        .iter()
        .filter(|r| r.owner == me)
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.name(),
                "stops": r.stops,
                "vehicles": sim.vehicles_on(r.id).map(|v| v.id).collect::<Vec<_>>(),
            })
        })
        .collect();
    let industries: Vec<Value> = sim
        .industries
        .iter()
        .map(|i| {
            json!({
                "id": i.id,
                "kind": i.kind,
                "name": i.name,
                "tile": i.tile,
                "size": i.size(),
                "town": i.town,
                "produces": i.kind.produces(),
                "accepts": i.kind.accepts(),
                "produced_last_month": i.produced_last_month,
                "transported_last_month": i.transported_last_month,
                "received_last_month": i.received_last_month,
            })
        })
        .collect();
    let companies: Vec<Value> = sim
        .companies
        .iter()
        .map(|o| {
            json!({
                "id": o.id,
                "name": o.name,
                "money": o.money,
                "bankrupt": o.bankrupt,
                "stops": sim.stations.iter().filter(|s| s.owner == o.id).count(),
                "buses": sim.vehicles.iter().filter(|v| v.owner == o.id).count(),
                "roads": sim.roads.count_owned(o.id),
            })
        })
        .collect();
    json!({
        "date": sim.date().label(),
        "day": sim.day(),
        "map_size": sim.size,
        "me": {
            "id": me,
            "name": c.name,
            "money": c.money,
            "bankrupt": c.bankrupt,
            "months_in_red": c.red_months,
            "public_opinion": c.opinion,
            "ridership_pct": (ridership(c.opinion) * 100.0).round(),
            "this_year": cat(&c.ledger.this_year),
            "last_year": cat(&c.ledger.last_year),
            "last_months_net": c.ledger.months.iter().rev().take(6).rev().collect::<Vec<_>>(),
        },
        "companies": companies,
        "towns": towns,
        "industries": industries,
        "my_stations": mine.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "rival_stations": theirs.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "my_routes": routes,
        "my_vehicles": vehicles,
        "latest_news_id": sim.news.last().map_or(0, |n| n.id),
        "prices": prices(sim),
        "difficulty": sim.difficulty.label(),
    })
}

fn prices(sim: &Sim) -> Value {
    use crate::sim::stations::StationKind;
    use crate::sim::vehicles::{Carries, VehicleKind};
    let tile_m = |tiles: u32| sim.scale.metres(tiles as f32).round() as u32;
    let (bus, truck) = (VehicleKind::Bus, VehicleKind::Truck);
    json!({
        "road_tile": sim.price(Price::RoadTile),
        "road_slope_extra_per_unit": sim.price(Price::RoadSlope),
        "road_remove": sim.price(Price::RoadRemove),
        "road_upkeep_per_tile_year": sim.price(Price::RoadUpkeep),
        "stop": sim.price(Price::Stop(StationKind::Bus)),
        "stop_upkeep_year": sim.price(Price::StopUpkeep),
        "stop_catchment_radius": sim.catchment_reach(),
        "bus": sim.price(Price::Vehicle(bus)),
        "bus_resale_pct": BUS_RESALE_PCT,
        "bus_running_year": sim.price(Price::Running(bus)),
        "bus_capacity": bus.spec().capacity,
        "bus_tiles_per_day": bus.spec().tiles_per_tick(sim.scale) * TICKS_PER_DAY as f32,
        "models": VehicleKind::ALL
            .iter()
            .map(|&k| {
                let list: Vec<Value> = k
                    .models()
                    .iter()
                    .enumerate()
                    .map(|(i, m)| {
                        json!({
                            "model": i,
                            "name": m.name,
                            "price": sim.model_price(k, i as u8),
                            "running_year": sim.model_running(k, i as u8),
                            "capacity_pct": m.capacity_pct,
                            "speed_pct": m.speed_pct,
                            "reliability": m.reliability,
                        })
                    })
                    .collect();
                (format!("{k:?}").to_lowercase(), list)
            })
            .collect::<std::collections::BTreeMap<_, _>>(),
        "truck_stop": sim.price(Price::Stop(StationKind::Truck)),
        "truck": sim.price(Price::Vehicle(truck)),
        "truck_running_year": sim.price(Price::Running(truck)),
        "truck_capacity_tonnes": truck.spec().capacity,
        "freight_cents_per_tonne_base_and_per_tile": crate::sim::industry::Cargo::ALL
            .iter()
            .map(|&c| {
                let (base, per_km) = sim.rate_cents(Carries::Cargo(c));
                let per_tile = (per_km as f32 * sim.scale.metres_per_tile / 1000.0).round() as i64;
                (c.name().to_lowercase(), (base, per_tile))
            })
            .collect::<std::collections::BTreeMap<_, _>>(),
        "demolish_house_base": sim.price(Price::HouseDemolish),
        "demolish_house_per_resident": sim.price(Price::HouseDemolishPerResident),
        "opinion_lost_per_house": format!("{OPINION_PER_HOUSE} + 1 per {OPINION_RESIDENTS_PER_POINT} residents"),
        "opinion_low": OPINION_LOW,
        "fare_example_10_tiles": sim.delivery_pay(Carries::Passengers, tile_m(10), 1),
        "fare_example_30_tiles": sim.delivery_pay(Carries::Passengers, tile_m(30), 3),
    })
}

pub const LEGEND: &str = "~ water, . land, ^ too steep for road, # town road, = your road, \
r rival road, h house, H big house (60+ people), S your stop, s rival stop, \
F farm, M mine, X smelter, K factory, D depot, \
* town centre. Rows are z (north at top), columns are x; tile (x,z).";

/// An ASCII map of the window starting at (x0, z0), with coordinate rulers.
pub fn map(sim: &Sim, world: &World, me: CompanyId, x0: u32, z0: u32, w: u32, h: u32) -> String {
    let x1 = (x0 + w).min(sim.size);
    let z1 = (z0 + h).min(sim.size);
    let mut out = String::new();
    // Column ruler: tens then units.
    out.push_str("     ");
    for x in x0..x1 {
        out.push(if x % 10 == 0 {
            char::from(b'0' + ((x / 10) % 10) as u8)
        } else {
            ' '
        });
    }
    out.push('\n');
    out.push_str("     ");
    for x in x0..x1 {
        out.push(char::from(b'0' + (x % 10) as u8));
    }
    out.push('\n');
    let centres: Vec<Tile> = sim.towns.iter().map(|t| t.center).collect();
    for z in z0..z1 {
        out.push_str(&format!("{z:>4} "));
        for x in x0..x1 {
            let t = (x, z);
            let ch = if let Some(s) = sim.station_at(t) {
                if s.owner == me { 'S' } else { 's' }
            } else if sim.roads.has(t) {
                if centres.contains(&t) {
                    '*'
                } else {
                    match sim.roads.owner(t) {
                        Some(Owner::Town) => '#',
                        Some(Owner::Company(c)) if c == me => '=',
                        _ => 'r',
                    }
                }
            } else if let Some(ind) = sim.industry_at(t) {
                ind.kind.letter()
            } else if let Some(hs) = sim.house_at(t) {
                if hs.population >= 60 { 'H' } else { 'h' }
            } else if world.tile_is_wet(x, z) {
                '~'
            } else if world.tile_slope(x, z) > ROAD_MAX_SLOPE {
                '^'
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push('\n');
    }
    out
}

fn help() -> Value {
    json!({
        "requests": {
            "observe": "{\"op\":\"observe\"}: date, your money and books, towns, stops, buses, rivals, prices",
            "map": "{\"op\":\"map\",\"x\":0,\"z\":0,\"w\":64,\"h\":64}: ASCII map (max 128x128)",
            "quote": "{\"op\":\"quote\",\"command\":{...}}: cost or refusal, changes nothing",
            "do": "{\"op\":\"do\",\"command\":{...}}: carry out a command",
            "plan_road": "{\"op\":\"plan_road\",\"from\":[x,z],\"to\":[x,z]}: a buildable path and its cost",
            "route": "{\"op\":\"route\",\"from\":[x,z],\"to\":[x,z]}: can buses drive it now",
            "news": "{\"op\":\"news\",\"since\":ID}: news after an id",
            "wait": "{\"op\":\"wait\",\"days\":N}: let N days pass (1-365)",
        },
        "commands": {
            "build_road": "{\"type\":\"build_road\",\"path\":[[x,z],...]}: adjacent tiles in order",
            "remove_road": "{\"type\":\"remove_road\",\"tiles\":[[x,z],...]}: your own road only",
            "build_station": "{\"type\":\"build_station\",\"tile\":[x,z]}: a bus stop on a straight road",
            "remove_station": "{\"type\":\"remove_station\",\"station\":ID}",
            "build_truck_stop": "{\"type\":\"build_truck_stop\",\"tile\":[x,z]}: on a straight road; gets cargo from industry within the catchment and delivers to industry there that takes it",
            "buy_truck": "{\"type\":\"buy_truck\",\"route\":ROUTE_ID or [STOP_ID,...],\"cargo\":\"food|ore|steel|goods\"}: truck stops only; some stop must get the cargo and another take it",
            "demolish_house": "{\"type\":\"demolish_house\",\"tile\":[x,z]}: costs money and public opinion; below opinion_low fewer people ride",
            "buy_bus": "{\"type\":\"buy_bus\",\"route\":ROUTE_ID or [STOP_ID,...]}: a list is two or more of your stops joined by road (your route with those stops, made if new)",
            "sell_bus": "{\"type\":\"sell_bus\",\"vehicle\":ID}",
            "set_route": "{\"type\":\"set_route\",\"vehicle\":ID,\"route\":ROUTE_ID or [STOP_ID,...]}",
            "create_route": "{\"type\":\"create_route\",\"stops\":[STOP_ID,...]}: a route with no vehicles yet",
            "edit_route": "{\"type\":\"edit_route\",\"route\":ID,\"stops\":[STOP_ID,...]}: every vehicle on it follows",
            "delete_route": "{\"type\":\"delete_route\",\"route\":ID}: once it has no vehicles",
        },
        "rules": "Stops gather passengers from houses within the catchment square while a bus calls. \
    Buses carry them to other stops for a fare that grows with distance and drops if the trip is slow. \
    Towns served by buses grow faster. Several month-ends in a row with negative money is bankruptcy (difficulty sets how many: Easy 6, Normal 4, Hard 3).",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(sim: &mut Sim, w: &World, line: &str) -> Value {
        match handle_line(sim, w, 1, line) {
            Outcome::Now(r) => serde_json::to_value(&r).unwrap(),
            Outcome::WaitUntil(t) => json!({ "wait_until": t }),
        }
    }

    #[test]
    fn an_agent_can_look_plan_build_and_run_a_bus() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let mut sim = Sim::new(&w, 1);
        let obs = run(&mut sim, &w, r#"{"op":"observe"}"#);
        assert_eq!(obs["data"]["me"]["id"], 1);
        let towns = obs["data"]["towns"].as_array().unwrap();
        assert!(towns.len() >= 2);
        let (a, b) = (&towns[0]["center"], &towns[1]["center"]);
        let m = run(&mut sim, &w, r#"{"op":"map","w":40,"h":10}"#);
        assert!(m["data"]["map"].as_str().unwrap().lines().count() == 12);
        let plan = run(
            &mut sim,
            &w,
            &format!(r#"{{"op":"plan_road","from":{a},"to":{b}}}"#),
        );
        let path = &plan["data"]["path"];
        let built = run(
            &mut sim,
            &w,
            &format!(r#"{{"op":"do","command":{{"type":"build_road","path":{path}}}}}"#),
        );
        assert_eq!(built["ok"], true, "{built}");
        // A stop at each centre: town centres sit on a straight street.
        let mut stops = vec![];
        for c in [a, b] {
            let r = run(
                &mut sim,
                &w,
                &format!(r#"{{"op":"do","command":{{"type":"build_station","tile":{c}}}}}"#),
            );
            if r["ok"] == true {
                stops.push(r["data"]["station"].clone());
            } else {
                // A crossing: try the next tile along.
                let (x, z) = (c[0].as_u64().unwrap() + 1, c[1].as_u64().unwrap());
                let r = run(
                    &mut sim,
                    &w,
                    &format!(
                        r#"{{"op":"do","command":{{"type":"build_station","tile":[{x},{z}]}}}}"#
                    ),
                );
                assert_eq!(r["ok"], true, "{r}");
                stops.push(r["data"]["station"].clone());
            }
        }
        let bus = run(
            &mut sim,
            &w,
            &format!(
                r#"{{"op":"do","command":{{"type":"buy_bus","route":[{},{}]}}}}"#,
                stops[0], stops[1]
            ),
        );
        assert_eq!(bus["data"]["vehicle"], 1, "{bus}");
        let wait = run(&mut sim, &w, r#"{"op":"wait","days":3}"#);
        assert_eq!(wait["wait_until"], 3 * TICKS_PER_DAY);
        let bad = run(&mut sim, &w, r#"{"op":"fly"}"#);
        assert_eq!(bad["ok"], false);
        let news = run(&mut sim, &w, r#"{"op":"news"}"#);
        assert!(!news["data"]["news"].as_array().unwrap().is_empty());
    }
}
