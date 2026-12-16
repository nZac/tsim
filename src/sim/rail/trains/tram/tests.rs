use super::*;
use crate::sim::command::Command;
use crate::sim::company::PLAYER;
use crate::sim::grid::l_path;
use crate::sim::rail::TrackKind;
use crate::sim::towns::{House, Zone};
use crate::sim::vehicles::State;
use crate::world::World;

fn empty() -> (World, Sim) {
    let w = World::flat(1, 77, 1);
    let mut s = Sim::new(&w, 1);
    s.industries.clear();
    s.houses.clear();
    s.after_load();
    s.company_mut(PLAYER).money = 50_000_000;
    (w, s)
}

fn go(w: &World, s: &mut Sim, c: Command) {
    s.apply(w, PLAYER, &c)
        .unwrap_or_else(|e| panic!("{c:?}: {e}"));
}

fn road(w: &World, s: &mut Sim, path: Vec<Tile>) {
    go(w, s, Command::BuildRoad { path });
}

fn tram_track(path: Vec<Tile>) -> Command {
    Command::BuildTrack {
        path,
        kind: TrackKind::Tram,
    }
}

fn stop(w: &World, s: &mut Sim, tile: Tile) -> StationId {
    go(w, s, Command::BuildStation { tile });
    s.stations.last().unwrap().id
}

fn people(s: &mut Sim, tiles: &[Tile]) {
    for &tile in tiles {
        s.add_house(House {
            tile,
            town: 0,
            population: 400,
            style: 0,
            zone: Zone::Residential,
            tier: 0,
            jobs: 0,
        });
    }
    s.after_load();
}

fn buy_tram(w: &World, s: &mut Sim, stops: &[StationId]) -> crate::sim::vehicles::VehicleId {
    go(
        w,
        s,
        Command::BuyTram {
            route: RouteSpec::Stops(stops.to_vec()),
        },
    );
    s.vehicles.last().unwrap().id
}

fn run(w: &World, s: &mut Sim, ticks: u64) {
    for _ in 0..ticks {
        s.step(w);
    }
}

/// A street along z=60 from x=20 to 100 with a tram line down all of it and
/// a stop near each end, houses by both.
fn street() -> (World, Sim, StationId, StationId) {
    let (w, mut s) = empty();
    road(&w, &mut s, l_path((20, 60), (100, 60)));
    go(&w, &mut s, tram_track(l_path((20, 60), (100, 60))));
    let a = stop(&w, &mut s, (30, 60));
    let b = stop(&w, &mut s, (90, 60));
    people(&mut s, &[(30, 57), (32, 63), (90, 57), (88, 63)]);
    (w, s, a, b)
}

#[test]
fn tram_track_needs_a_road_and_follows_it() {
    let (w, mut s) = empty();
    let bare = l_path((20, 60), (30, 60));
    let r = s.quote(&w, PLAYER, &tram_track(bare.clone())).unwrap_err();
    assert_eq!(r.reason, "TRAM TRACK GOES ON ROADS");
    road(&w, &mut s, bare.clone());
    s.quote(&w, PLAYER, &tram_track(bare)).unwrap();
    // A street corner is a piece for trams (it is not for heavy rail).
    road(&w, &mut s, l_path((30, 60), (30, 70)));
    let corner: Vec<Tile> = (20..=30)
        .map(|x| (x, 60))
        .chain((61..=70).map(|z| (30, z)))
        .collect();
    go(&w, &mut s, tram_track(corner));
    assert_eq!(s.rail.kind((30, 60)), Some(TrackKind::Tram));
    assert_eq!(
        s.rail.links((30, 60)),
        Dir8::W.bit() | Dir8::S.bit(),
        "a 90 degree corner in one tile"
    );
    // Diagonal links are not streets.
    road(&w, &mut s, l_path((50, 50), (51, 50)));
    road(&w, &mut s, l_path((51, 51), (50, 51)));
    let r = s
        .quote(&w, PLAYER, &tram_track(vec![(50, 50), (51, 51)]))
        .unwrap_err();
    assert!(r.reason.contains("FOLLOWS THE ROAD"), "{r:?}");
    // Two roads side by side but not joined: no way from one to the other.
    let r = s
        .quote(&w, PLAYER, &tram_track(vec![(50, 50), (50, 51)]))
        .unwrap_err();
    assert!(r.reason.contains("FOLLOWS THE ROAD"), "{r:?}");
}

#[test]
fn tram_track_is_cheaper_than_rail_and_paid_by_length() {
    let (w, mut s) = empty();
    let path = l_path((20, 60), (60, 60));
    road(&w, &mut s, path.clone());
    let tram = s.quote(&w, PLAYER, &tram_track(path.clone())).unwrap();
    let heavy_path = l_path((20, 62), (60, 62));
    let heavy = s
        .quote(
            &w,
            PLAYER,
            &Command::BuildTrack {
                path: heavy_path,
                kind: TrackKind::Heavy,
            },
        )
        .unwrap();
    assert!(tram > 0 && tram * 2 < heavy, "tram {tram}, heavy {heavy}");
    let before = s.company(PLAYER).money;
    go(&w, &mut s, tram_track(path.clone()));
    assert_eq!(before - s.company(PLAYER).money, tram);
    // Laying it again is free; lifting it is priced per tile, and cheaper.
    assert_eq!(s.quote(&w, PLAYER, &tram_track(path.clone())), Ok(0));
    let lift = s
        .quote(&w, PLAYER, &Command::RemoveTrack { tiles: path })
        .unwrap();
    assert_eq!(lift, 41 * s.price(Price::TramRemove));
    assert!(s.price(Price::TramRemove) < s.price(Price::RailRemove));
    assert!(s.price(Price::TramUpkeep) < s.price(Price::RailUpkeep));
    assert!(
        s.price(Price::Vehicle(VehicleKind::Tram)) < s.price(Price::Vehicle(VehicleKind::Train))
    );
}

#[test]
fn tram_upkeep_is_charged_monthly() {
    let (w, mut s) = empty();
    let path = l_path((20, 60), (60, 60));
    road(&w, &mut s, path.clone());
    let base = s.company(PLAYER).money;
    s.end_month();
    let roads_only = base - s.company(PLAYER).money;
    go(&w, &mut s, tram_track(path));
    let base = s.company(PLAYER).money;
    s.end_month();
    let with_tram = base - s.company(PLAYER).money;
    assert!(with_tram > roads_only, "{with_tram} vs {roads_only}");
}

#[test]
fn road_and_tram_share_a_tile() {
    let (w, mut s, a, b) = street();
    let u = s.tile_use((40, 60));
    assert!(u.road && u.rail == Some(TrackKind::Tram));
    // Stops stand on tram track.
    assert_eq!(s.tile_use((30, 60)).station, Some(a));
    // The road can't be lifted from under the track; the track can go first.
    let r = s
        .quote(
            &w,
            PLAYER,
            &Command::RemoveRoad {
                tiles: vec![(40, 60)],
            },
        )
        .unwrap_err();
    assert!(r.reason.contains("TRAM TRACK"), "{r:?}");
    // A side street can join the road where the tram runs.
    go(
        &w,
        &mut s,
        Command::BuildRoad {
            path: l_path((40, 60), (40, 66)),
        },
    );
    assert!(s.roads.connects((40, 60), crate::sim::grid::Dir::S));
    // Heavy rail can't take a tile with tram track on it.
    let r = s
        .quote(
            &w,
            PLAYER,
            &Command::BuildTrack {
                path: vec![(45, 59), (45, 60), (45, 61)],
                kind: TrackKind::Heavy,
            },
        )
        .unwrap_err();
    assert!(r.reason.contains("TRAM TRACK IN THE WAY"), "{r:?}");
    // A tram line takes no signals.
    let r = s
        .quote(
            &w,
            PLAYER,
            &Command::PlaceSignal {
                tile: (45, 60),
                heading: Dir8::E,
                kind: crate::sim::rail::SignalKind::Block,
            },
        )
        .unwrap_err();
    assert!(r.reason.contains("WITHOUT SIGNALS"), "{r:?}");
    // Lifting the track leaves the road, and the stops.
    let tiles = l_path((20, 60), (100, 60));
    go(&w, &mut s, Command::RemoveTrack { tiles });
    assert!(s.rail.tiles().next().is_none());
    assert!(s.roads.has((40, 60)));
    assert!(s.station(a).is_some() && s.station(b).is_some());
}

#[test]
fn heavy_rail_still_crosses_a_plain_road_but_not_tram_road() {
    let (w, mut s) = empty();
    road(&w, &mut s, l_path((20, 60), (60, 60)));
    let cross = |x: u32| Command::BuildTrack {
        path: vec![(x, 59), (x, 60), (x, 61)],
        kind: TrackKind::Heavy,
    };
    go(&w, &mut s, cross(30));
    go(&w, &mut s, tram_track(l_path((35, 60), (60, 60))));
    assert!(s.quote(&w, PLAYER, &cross(40)).is_err());
}

#[test]
fn a_tram_needs_tram_track_at_every_stop() {
    let (w, mut s) = empty();
    road(&w, &mut s, l_path((20, 60), (100, 60)));
    go(&w, &mut s, tram_track(l_path((20, 60), (50, 60))));
    let a = stop(&w, &mut s, (30, 60));
    let b = stop(&w, &mut s, (90, 60));
    let cmd = Command::BuyTram {
        route: RouteSpec::Stops(vec![a, b]),
    };
    let r = s.quote(&w, PLAYER, &cmd).unwrap_err();
    assert!(r.reason.starts_with("NO TRAM TRACK AT"), "{r:?}");
    // Track to the second stop, but with a gap.
    go(&w, &mut s, tram_track(l_path((60, 60), (100, 60))));
    let r = s.quote(&w, PLAYER, &cmd).unwrap_err();
    assert!(r.reason.starts_with("NO TRAM TRACK FROM"), "{r:?}");
    go(&w, &mut s, tram_track(l_path((50, 60), (60, 60))));
    assert_eq!(
        s.quote(&w, PLAYER, &cmd),
        Ok(s.price(Price::Vehicle(VehicleKind::Tram)))
    );
    // Buses can't be bought as trams, and trams can't take rail stations'
    // route: a route of bus stops fits both vehicles.
    assert!(
        s.quote(
            &w,
            PLAYER,
            &Command::BuyBus {
                route: RouteSpec::Stops(vec![a, b])
            }
        )
        .is_ok()
    );
}

#[test]
fn a_tram_runs_its_route_and_carries_passengers() {
    let (w, mut s, a, b) = street();
    let before = s.company(PLAYER).money;
    let id = buy_tram(&w, &mut s, &[a, b]);
    let price = s.price(Price::Vehicle(VehicleKind::Tram));
    assert_eq!(before - s.company(PLAYER).money, price);
    let v = s.vehicle(id).unwrap();
    assert_eq!(v.kind(), VehicleKind::Tram);
    assert_eq!(v.name, "TRAM 1");
    assert_eq!(v.capacity, TRAM_CAPACITY);
    let tr = v.train.as_ref().unwrap();
    assert!(tr.is_tram() && tr.cars.len() == 1);
    assert!((tr.length_m() - 16.0).abs() < 0.01);
    assert!(tr.top_speed() * 3.6 <= TRAM_SPEED_KMH + 0.01);
    let (mut top, mut arrivals, mut was_loading) = (0.0f32, 0, true);
    for _ in 0..9000 {
        s.step(&w);
        let v = s.vehicle(id).expect("the tram is not wrecked");
        top = top.max(v.train.as_ref().unwrap().speed_kmh());
        let loading = matches!(v.state, State::Loading(_));
        arrivals += (loading && !was_loading) as u32;
        was_loading = loading;
    }
    assert!(arrivals >= 4, "it shuttles between the stops: {arrivals}");
    assert!(top > 30.0 && top <= TRAM_SPEED_KMH + 0.01, "{top}");
    let v = s.vehicle(id).unwrap();
    assert!(
        v.profit_this_year > 0 || v.profit_last_year > 0,
        "it earns fares"
    );
    assert!(s.station(a).unwrap().boarded_month + s.station(a).unwrap().boarded_last_month > 0);
    // It is paid for and runs at a cost.
    assert!(s.running_cost(v) == s.price(Price::Running(VehicleKind::Tram)));
}

#[test]
fn a_tram_goes_round_street_corners_slowly() {
    let (w, mut s) = empty();
    // An L: east along z=60, then south along x=60.
    let path: Vec<Tile> = (20..=60)
        .map(|x| (x, 60))
        .chain((61..=100).map(|z| (60, z)))
        .collect();
    road(&w, &mut s, path.clone());
    go(&w, &mut s, tram_track(path));
    let a = stop(&w, &mut s, (28, 60));
    let b = stop(&w, &mut s, (60, 92));
    people(&mut s, &[(28, 57), (60, 95), (56, 92)]);
    let id = buy_tram(&w, &mut s, &[a, b]);
    let mut corner_top: f32 = 0.0;
    let (mut at_b, mut at_a, mut was_loading) = (0, 0, true);
    for _ in 0..9000 {
        s.step(&w);
        let v = s.vehicle(id).unwrap();
        let t = v.train.as_ref().unwrap();
        let on_corner = t.trail.iter().any(|n| n.0 == (60, 60));
        let (p, _) = t.point_at(s.scale, t.head);
        if on_corner && (p[0] - 60.5).abs() < 1.0 && (p[1] - 60.5).abs() < 1.0 {
            corner_top = corner_top.max(t.speed_kmh());
        }
        let loading = matches!(v.state, State::Loading(_));
        if loading && !was_loading {
            if v.next == 1 {
                at_b += 1;
            } else {
                at_a += 1;
            }
        }
        was_loading = loading;
    }
    assert!(
        at_a >= 1 && at_b >= 2,
        "round the corner and back: {at_a} {at_b}"
    );
    assert!(corner_top < 25.0, "slow through the corner: {corner_top}");
}

#[test]
fn trams_and_buses_share_the_road_without_hindering_each_other() {
    let (w, mut s, a, b) = street();
    let tram = buy_tram(&w, &mut s, &[a, b]);
    go(
        &w,
        &mut s,
        Command::BuyBus {
            route: RouteSpec::Stops(vec![a, b]),
        },
    );
    let bus = s.vehicles.last().unwrap().id;
    let (mut tram_stops, mut bus_stops) = (0, 0);
    let (mut tl, mut bl) = (true, true);
    for _ in 0..9000 {
        s.step(&w);
        let t = matches!(s.vehicle(tram).unwrap().state, State::Loading(_));
        let b = matches!(s.vehicle(bus).unwrap().state, State::Loading(_));
        tram_stops += (t && !tl) as u32;
        bus_stops += (b && !bl) as u32;
        (tl, bl) = (t, b);
    }
    assert!(tram_stops >= 4, "{tram_stops}");
    assert!(bus_stops >= 4, "{bus_stops}");
}

#[test]
fn lifting_track_under_a_tram_is_refused() {
    let (w, mut s, a, b) = street();
    buy_tram(&w, &mut s, &[a, b]);
    let r = s
        .quote(
            &w,
            PLAYER,
            &Command::RemoveTrack {
                tiles: vec![(30, 60)],
            },
        )
        .unwrap_err();
    assert!(r.reason.contains("TRAIN IN THE WAY"), "{r:?}");
}

#[test]
fn selling_a_tram_frees_its_track_and_trams_save_and_load() {
    let (w, mut s, a, b) = street();
    let id = buy_tram(&w, &mut s, &[a, b]);
    run(&w, &mut s, 400);
    let json = serde_json::to_string(&s.vehicles).unwrap();
    let back: Vec<crate::sim::vehicles::Vehicle> = serde_json::from_str(&json).unwrap();
    assert_eq!(back[0].kind(), VehicleKind::Tram);
    assert!(back[0].train.as_ref().unwrap().is_tram());
    go(&w, &mut s, Command::SellBus { vehicle: id });
    assert!(s.rail.held_tiles(id).is_empty());
    assert!(s.vehicle(id).is_none());
}

/// A tram waits anywhere in the street (it has no signals), so two trams can
/// share a loop and trade stops. On a single line with a dead end each way
/// they cannot pass: a second tram needs a loop.
#[test]
fn two_trams_share_a_loop_without_deadlock() {
    let (w, mut s) = empty();
    let mut ring: Vec<Tile> = (20..=60).map(|x| (x, 40)).collect();
    ring.extend((41..=60).map(|z| (60, z)));
    ring.extend((20..60).rev().map(|x| (x, 60)));
    ring.extend((41..60).rev().map(|z| (20, z)));
    ring.push((20, 40));
    road(&w, &mut s, ring.clone());
    go(&w, &mut s, tram_track(ring));
    let a = stop(&w, &mut s, (40, 40));
    let b = stop(&w, &mut s, (40, 60));
    people(&mut s, &[(40, 37), (40, 63)]);
    let trams = [buy_tram(&w, &mut s, &[a, b]), {
        run(&w, &mut s, 60);
        buy_tram(&w, &mut s, &[a, b])
    }];
    let mut arrivals = [0u32; 2];
    let mut was = [true; 2];
    for _ in 0..20000 {
        s.step(&w);
        for (k, &id) in trams.iter().enumerate() {
            let loading = matches!(s.vehicle(id).unwrap().state, State::Loading(_));
            arrivals[k] += (loading && !was[k]) as u32;
            was[k] = loading;
        }
    }
    assert!(arrivals.iter().all(|&n| n >= 30), "{arrivals:?}");
}
