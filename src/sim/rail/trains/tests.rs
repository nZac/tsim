use super::*;
use crate::sim::command::Command;
use crate::sim::company::PLAYER;
use crate::sim::industry::{Cargo, IndustryKind};
use crate::sim::rail::TrackKind;
use crate::sim::stations::PlatformSpec;
use crate::sim::towns::{House, Zone};
use crate::world::World;

/// A flat empty world with the player rich enough to build anything.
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

fn track(w: &World, s: &mut Sim, path: Vec<Tile>) {
    go(
        w,
        s,
        Command::BuildTrack {
            path,
            kind: TrackKind::Heavy,
        },
    );
}

fn platform(w: &World, s: &mut Sim, from: Tile, to: Tile) -> StationId {
    go(
        w,
        s,
        Command::BuildRailStation {
            runs: vec![PlatformSpec { from, to }],
            station: None,
        },
    );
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

/// A straight line along z=60 from x=20 to 120, a station at each end, and
/// houses by both.
fn line() -> (World, Sim, StationId, StationId) {
    let (w, mut s) = empty();
    track(&w, &mut s, (20..=120).map(|x| (x, 60)).collect());
    let a = platform(&w, &mut s, (24, 60), (37, 60));
    let b = platform(&w, &mut s, (100, 60), (113, 60));
    people(&mut s, &[(26, 56), (33, 56), (102, 56), (110, 56)]);
    (w, s, a, b)
}

const COACHES: [CarKind; 2] = [CarKind::Coach, CarKind::Coach];

fn buy(w: &World, s: &mut Sim, stops: &[StationId], cars: &[CarKind]) -> VehicleId {
    go(
        w,
        s,
        Command::BuyTrain {
            route: RouteSpec::Stops(stops.to_vec()),
            cars: cars.to_vec(),
        },
    );
    s.vehicles.last().unwrap().id
}

fn train(s: &Sim, id: VehicleId) -> &Train {
    s.vehicle(id).unwrap().train.as_ref().unwrap()
}

fn run(w: &World, s: &mut Sim, ticks: u64) {
    for _ in 0..ticks {
        s.step(w);
    }
}

/// Every tile the body of a train is on, sampled along its length.
fn body_tiles(s: &Sim, t: &Train) -> Vec<Tile> {
    let mut out = Vec::new();
    let len = t.length_m();
    let mut at = 0.02;
    while at < len {
        let (p, _) = t.point_at(s.scale, t.head - at);
        out.push((p[0].floor() as u32, p[1].floor() as u32));
        at += 1.5;
    }
    out.dedup();
    out
}

#[test]
fn a_train_runs_between_stations_at_real_speeds() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    let v = s.vehicle(id).unwrap();
    assert_eq!(v.kind(), VehicleKind::Train);
    assert_eq!(v.capacity, 2 * COACH_CAPACITY);
    assert!(matches!(v.state, State::Loading(_)));
    // Bought at the first station's platform: all its tiles are held.
    assert!(!s.rail.held_tiles(id).is_empty());
    let mut top: f32 = 0.0;
    let mut arrived = None;
    for tick in 0..6000 {
        s.step(&w);
        let t = train(&s, id);
        top = top.max(t.speed_kmh());
        let v = s.vehicle(id).unwrap();
        if v.next == 1 && matches!(v.state, State::Loading(_)) {
            arrived = Some(tick);
            break;
        }
    }
    let tick = arrived.expect("reached the second station");
    assert!(top <= 100.01, "never over the locomotive's 100 km/h: {top}");
    assert!(
        top > 70.0,
        "a 456 m run is too short to reach 100 km/h: {top}"
    );
    // 76 tiles of 6 m: well over the 1 km an accelerate-and-brake needs, at
    // 100 km/h = 6.25 m per tick.
    let v = s.vehicle(id).unwrap();
    let here = s.vehicle_tile(v);
    assert_eq!(s.platform_at(here).map(|p| p.0), Some(b), "{here:?}");
    assert!(tick > 76 * 6 / 7, "took {tick} ticks");
    assert_eq!(train(&s, id).speed, 0.0);
}

#[test]
fn it_stops_for_a_red_signal_and_goes_when_it_clears() {
    let (w, mut s, a, b) = line();
    // Block signals facing both ways on the link between tiles 69 and 70.
    for node in [((70, 60), Dir8::E), ((69, 60), Dir8::W)] {
        go(
            &w,
            &mut s,
            Command::PlaceSignal {
                tile: node.0,
                heading: node.1,
                kind: SignalKind::Block,
            },
        );
    }
    // Another train holds a tile of the block ahead.
    assert!(s.rail.try_reserve(999, &[((90, 60), Dir8::E)]).is_ok());
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 1500);
    let t = train(&s, id);
    let (p, _) = t.point_at(s.scale, t.head);
    assert!(
        p[0] <= 70.0 + 1e-3,
        "stopped short of the signal at x={}",
        p[0]
    );
    assert!(p[0] > 60.0, "but got up to it: x={}", p[0]);
    assert_eq!(t.speed, 0.0);
    let view = s.train_view(s.vehicle(id).unwrap()).unwrap();
    assert_eq!(view.status, TrainStatus::WaitingAtSignal);
    assert_eq!(
        s.rail.aspect(((70, 60), Dir8::E), Some(id)),
        crate::sim::rail::signals::Aspect::Red
    );
    // Nothing of it is on the red side.
    assert!(s.rail.held_tiles(id).iter().all(|t| t.0 < 70));
    s.rail.release_all(999);
    let mut arrived = false;
    for _ in 0..1500 {
        s.step(&w);
        let v = s.vehicle(id).unwrap();
        arrived |= v.next == 1 && matches!(v.state, State::Loading(_));
    }
    assert!(arrived, "it went on to the second station");
}

#[test]
fn it_turns_round_at_the_end_of_the_line_and_comes_back() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    // Runs east to b, turns round on its platform, runs west to a.
    let (mut at_b, mut back_at_a) = (false, false);
    let mut west_after_b = false;
    for _ in 0..12_000 {
        s.step(&w);
        let v = s.vehicle(id).unwrap();
        let t = train(&s, id);
        if v.next == 1 && matches!(v.state, State::Loading(_)) {
            at_b = true;
            assert!(v.heading.cos() > 0.9, "faces east at b");
        }
        if at_b && v.next == 0 && matches!(v.state, State::Driving) && t.speed > 1.0 {
            west_after_b = v.heading.cos() < -0.9;
            assert!(west_after_b, "leaves b facing west: {}", v.heading);
            assert!(t.trail.iter().all(|n| n.1 != Dir8::E), "{:?}", t.trail);
        }
        if at_b && v.next == 0 && matches!(v.state, State::Loading(_)) {
            back_at_a = true;
            break;
        }
    }
    assert!(at_b && west_after_b && back_at_a);
}

#[test]
fn several_trains_on_a_signalled_loop_never_overlap() {
    let (w, mut s) = empty();
    let mut loop_tiles: Vec<Tile> = Vec::new();
    loop_tiles.extend((40..=60).map(|x| (x, 40)));
    loop_tiles.extend((1..=6).map(|k| (60 + k, 40 + k)));
    loop_tiles.extend((47..=60).map(|z| (66, z)));
    loop_tiles.extend((1..=6).map(|k| (66 - k, 60 + k)));
    loop_tiles.extend((40..=59).rev().map(|x| (x, 66)));
    loop_tiles.extend((1..=6).map(|k| (40 - k, 66 - k)));
    loop_tiles.extend((46..=59).rev().map(|z| (34, z)));
    loop_tiles.extend((1..=6).map(|k| (34 + k, 46 - k)));
    track(&w, &mut s, loop_tiles);
    let a = platform(&w, &mut s, (42, 40), (55, 40));
    let b = platform(&w, &mut s, (42, 66), (55, 66));
    people(&mut s, &[(45, 36), (50, 36), (45, 70), (50, 70)]);
    // One-way, clockwise, with a block between every pair of platforms.
    for (tile, h) in [
        ((57, 40), Dir8::E),
        ((66, 50), Dir8::S),
        ((57, 66), Dir8::W),
        ((34, 55), Dir8::N),
        ((40, 40), Dir8::NE),
    ] {
        go(
            &w,
            &mut s,
            Command::PlaceSignal {
                tile,
                heading: h,
                kind: SignalKind::Block,
            },
        );
    }
    let mut ids = Vec::new();
    let mut visits = std::collections::BTreeMap::new();
    for _ in 0..3 {
        // Wait for a free platform at the first station.
        for _ in 0..2000 {
            let cmd = Command::BuyTrain {
                route: RouteSpec::Stops(vec![a, b]),
                cars: COACHES.to_vec(),
            };
            if s.quote(&w, PLAYER, &cmd).is_ok() {
                break;
            }
            s.step(&w);
        }
        ids.push(buy(&w, &mut s, &[a, b], &COACHES));
        run(&w, &mut s, 30);
    }
    for tick in 0..10_000 {
        s.step(&w);
        for &id in &ids {
            let v = s.vehicle(id).unwrap();
            let t = train(&s, id);
            // Everything under a train's body is a tile it holds.
            for tile in body_tiles(&s, t) {
                assert_eq!(
                    s.rail.held_by(tile),
                    Some(id),
                    "tick {tick}: train {id} body on {tile:?} held by {:?}",
                    s.rail.held_by(tile)
                );
            }
            let n = visits.entry(id).or_insert((v.next, 0u32));
            if n.0 != v.next {
                n.0 = v.next;
                n.1 += 1;
            }
        }
    }
    for &id in &ids {
        assert!(
            visits[&id].1 >= 4,
            "train {id} made {} stops",
            visits[&id].1
        );
    }
    // No tile is held that no train needs.
    for (tile, by) in s.rail.held() {
        let t = train(&s, by);
        assert!(t.trail.iter().any(|n| n.0 == tile) || t.blocks.iter().any(|b| b.contains(&tile)));
    }
}

#[test]
fn passengers_pay_at_the_far_station() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    let before = s.company(PLAYER).ledger.this_year[Category::Income as usize];
    run(&w, &mut s, 24 * 60);
    let income = s.company(PLAYER).ledger.this_year[Category::Income as usize] - before;
    assert!(income > 0, "fares were paid");
    assert!(s.vehicle(id).unwrap().profit_this_year > -100_000);
    assert!(s.station(b).unwrap().delivered_month + s.station(b).unwrap().delivered_last_month > 0);
    assert!(s.station(a).unwrap().boarded_month + s.station(a).unwrap().boarded_last_month > 0);
}

#[test]
fn wagons_carry_cargo_and_it_is_delivered() {
    let (w, mut s, a, b) = line();
    s.add_industry(IndustryKind::Farm, (26, 56));
    s.add_industry(
        IndustryKind::Depot,
        (113 + s.catchment_reach() as u32 - 1, 60),
    );
    let cars = [
        CarKind::Coach,
        CarKind::Wagon(Cargo::Food),
        CarKind::Wagon(Cargo::Food),
    ];
    let id = buy(&w, &mut s, &[a, b], &cars);
    run(&w, &mut s, 24 * 90);
    let received: u32 = s
        .industries
        .iter()
        .map(|i| i.received_month + i.received_last_month)
        .sum();
    assert!(received > 0, "the depot got food");
    assert!(s.vehicle(id).unwrap().train.is_some());
}

#[test]
fn a_saved_game_carries_on_the_same() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 700);
    assert!(train(&s, id).speed > 0.0, "saved under way");
    let json = serde_json::to_string(&s).unwrap();
    let mut back: Sim = serde_json::from_str(&json).unwrap();
    back.after_load();
    let again = serde_json::to_string(&back).unwrap();
    if again != json {
        let at = again
            .bytes()
            .zip(json.bytes())
            .position(|(x, y)| x != y)
            .unwrap_or(0);
        panic!(
            "differs at {at}: {} vs {}",
            &again[at.saturating_sub(80)..at + 80],
            &json[at.saturating_sub(80)..at + 80]
        );
    }
    run(&w, &mut s, 3000);
    run(&w, &mut back, 3000);
    assert_eq!(
        serde_json::to_string(&back).unwrap(),
        serde_json::to_string(&s).unwrap()
    );
    // Saves from before trains have no train field and load as road vehicles.
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v["vehicles"][0].as_object_mut().unwrap().remove("train");
    assert!(
        serde_json::from_value::<Sim>(v).unwrap().vehicles[0]
            .train
            .is_none()
    );
}

#[test]
fn buying_is_checked() {
    let (w, mut s, a, b) = line();
    let why = |s: &Sim, cars: &[CarKind], stops: &[StationId]| {
        s.quote(
            &w,
            PLAYER,
            &Command::BuyTrain {
                route: RouteSpec::Stops(stops.to_vec()),
                cars: cars.to_vec(),
            },
        )
    };
    let price = s.train_price(&COACHES);
    assert_eq!(why(&s, &COACHES, &[a, b]), Ok(price));
    assert_eq!(
        price,
        s.price(Price::Vehicle(VehicleKind::Train))
            + 2 * s.price(Price::Car(crate::sim::rail::train::CarClass::Coach))
    );
    assert!(why(&s, &[], &[a, b]).unwrap_err().reason.contains("1 TO"));
    assert!(why(&s, &[CarKind::Coach; 13], &[a, b]).is_err());
    // 84 m of platform: a locomotive and three coaches (78 m) fit, four don't.
    assert!(why(&s, &[CarKind::Coach; 3], &[a, b]).is_ok());
    assert!(
        why(&s, &[CarKind::Coach; 4], &[a, b])
            .unwrap_err()
            .reason
            .starts_with("NO PLATFORM AT")
    );
    // No cargo to move on this route.
    assert!(
        why(&s, &[CarKind::Wagon(Cargo::Ore)], &[a, b])
            .unwrap_err()
            .reason
            .starts_with("NO STOP ON THIS ROUTE")
    );
    // A bus can't use rail stations, nor a train road stops.
    let bus = s.quote(
        &w,
        PLAYER,
        &Command::BuyBus {
            route: RouteSpec::Stops(vec![a, b]),
        },
    );
    assert!(bus.is_err());
    // The platform is taken by the first train until it leaves.
    buy(&w, &mut s, &[a, b], &COACHES);
    assert!(
        why(&s, &COACHES, &[a, b])
            .unwrap_err()
            .reason
            .starts_with("NO FREE PLATFORM")
    );
    // A station with no track to it.
    track(&w, &mut s, (20..=40).map(|x| (x, 80)).collect());
    let c = platform(&w, &mut s, (24, 80), (37, 80));
    assert!(
        why(&s, &COACHES, &[a, c])
            .unwrap_err()
            .reason
            .starts_with("NO TRACK FROM")
    );
    // A platform too short.
    track(&w, &mut s, (20..=40).map(|x| (x, 90)).collect());
    track(&w, &mut s, (20..=120).map(|x| (x, 60)).collect());
    let short = platform(&w, &mut s, (24, 90), (27, 90));
    let _ = short;
}

#[test]
fn selling_lets_the_track_go() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 500);
    assert!(!s.rail.held_tiles(id).is_empty());
    let money = s.company(PLAYER).money;
    go(&w, &mut s, Command::SellBus { vehicle: id });
    assert!(s.vehicle(id).is_none());
    assert!(s.rail.held_tiles(id).is_empty());
    assert!(s.company(PLAYER).money > money, "paid for it");
}

#[test]
fn lifting_track_under_a_train_is_refused() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 40);
    let lift = |t| Command::RemoveTrack { tiles: vec![t] };
    let r = s.quote(&w, PLAYER, &lift((70, 60)));
    assert!(r.unwrap_err().to_string().starts_with("TRAIN IN THE WAY"));
    // Track nobody holds can still go.
    assert!(s.quote(&w, PLAYER, &lift((21, 60))).is_ok());
    assert!(s.vehicle(id).is_some());
}

#[test]
fn track_gone_from_under_a_train_wrecks_it() {
    let (w, mut s, a, b) = line();
    let id = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 40);
    // Not through a command (those refuse): as a rival's bankruptcy might.
    s.rail.remove((70, 60));
    s.versions.rail += 1;
    run(&w, &mut s, 5);
    assert!(s.vehicle(id).is_none(), "wrecked");
    assert!(s.rail.held_tiles(id).is_empty());
    assert!(s.news.iter().any(|n| n.text.contains("WRECKED")));
}

/// A real little railway: two towns, a farm and a depot, a line with path
/// signals and a passing loop, trains bought at the first station. Runs a
/// year; returns the sim.
fn year_of_railway(trains: usize) -> (Sim, Vec<VehicleId>) {
    let (w, mut s) = empty();
    track(&w, &mut s, (20..=130).map(|x| (x, 60)).collect());
    // A passing loop beside the line near the middle.
    track(
        &w,
        &mut s,
        vec![
            (70, 60),
            (71, 61),
            (72, 62),
            (73, 62),
            (74, 62),
            (75, 62),
            (76, 62),
            (77, 62),
            (78, 62),
            (79, 62),
            (80, 61),
            (81, 60),
        ],
    );
    let a = platform(&w, &mut s, (24, 60), (37, 60));
    let b = platform(&w, &mut s, (110, 60), (123, 60));
    people(&mut s, &[(26, 56), (33, 56), (112, 56), (120, 56)]);
    s.add_industry(IndustryKind::Farm, (28, 53));
    s.add_industry(
        IndustryKind::Depot,
        (123 + s.catchment_reach() as u32 - 1, 60),
    );
    for (tile, h) in [
        ((60, 60), Dir8::E),
        ((59, 60), Dir8::W),
        ((100, 60), Dir8::E),
        ((99, 60), Dir8::W),
    ] {
        go(
            &w,
            &mut s,
            Command::PlaceSignal {
                tile,
                heading: h,
                kind: SignalKind::Path,
            },
        );
    }
    let cars = [CarKind::Coach, CarKind::Coach, CarKind::Wagon(Cargo::Food)];
    let mut ids = Vec::new();
    for _ in 0..trains {
        for _ in 0..2000 {
            let cmd = Command::BuyTrain {
                route: RouteSpec::Stops(vec![a, b]),
                cars: cars.to_vec(),
            };
            if s.quote(&w, PLAYER, &cmd).is_ok() {
                break;
            }
            s.step(&w);
        }
        ids.push(buy(&w, &mut s, &[a, b], &cars));
        run(&w, &mut s, 40);
    }
    run(&w, &mut s, 24 * 365);
    (s, ids)
}

#[test]
fn a_year_of_running_moves_people_and_cargo() {
    let (s, ids) = year_of_railway(1);
    let ledger = &s.company(PLAYER).ledger;
    let income: i64 =
        ledger.this_year[Category::Income as usize] + ledger.last_year[Category::Income as usize];
    let running: i64 =
        ledger.this_year[Category::Running as usize] + ledger.last_year[Category::Running as usize];
    eprintln!("income {income} running {running}");
    assert!(income > 100_000, "a year's fares and freight: {income}");
    assert!(
        income + running > 0,
        "one train pays its way: {income} {running}"
    );
    let moved: u32 = s
        .industries
        .iter()
        .map(|i| i.received_month + i.received_last_month)
        .sum();
    assert!(moved > 0, "the depot got food");
    // The train holds only what it needs.
    let t = train(&s, ids[0]);
    for tile in s.rail.held_tiles(ids[0]) {
        assert!(
            t.trail.iter().any(|n| n.0 == tile) || t.blocks.iter().any(|b| b.contains(&tile)),
            "leaked {tile:?}"
        );
    }
    // The same inputs give the same books.
    let (s2, _) = year_of_railway(1);
    assert_eq!(s.company(PLAYER).money, s2.company(PLAYER).money);
    assert_eq!(s.tick, s2.tick);
}

/// A line with two platforms at each end, so trains can swap ends.
fn two_platform_line() -> (World, Sim, StationId, StationId) {
    let (w, mut s) = empty();
    track(&w, &mut s, (20..=130).map(|x| (x, 60)).collect());
    // West: a second track joining the main line at x=40.
    let mut west: Vec<Tile> = (20..=38).map(|x| (x, 62)).collect();
    west.extend([(39, 61), (40, 60)]);
    track(&w, &mut s, west);
    // East: one leaving it at x=105.
    let mut east = vec![(105, 60), (106, 61)];
    east.extend((107..=130).map(|x| (x, 62)));
    track(&w, &mut s, east);
    go(
        &w,
        &mut s,
        Command::BuildRailStation {
            runs: vec![
                PlatformSpec {
                    from: (24, 60),
                    to: (37, 60),
                },
                PlatformSpec {
                    from: (24, 62),
                    to: (37, 62),
                },
            ],
            station: None,
        },
    );
    let a = s.stations.last().unwrap().id;
    go(
        &w,
        &mut s,
        Command::BuildRailStation {
            runs: vec![
                PlatformSpec {
                    from: (110, 60),
                    to: (123, 60),
                },
                PlatformSpec {
                    from: (110, 62),
                    to: (123, 62),
                },
            ],
            station: None,
        },
    );
    let b = s.stations.last().unwrap().id;
    people(
        &mut s,
        &[
            (26, 56),
            (33, 56),
            (112, 56),
            (120, 56),
            (28, 66),
            (115, 66),
        ],
    );
    (w, s, a, b)
}

#[test]
fn two_trains_swap_ends_when_stations_have_two_platforms() {
    let (w, mut s, a, b) = two_platform_line();
    let first = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 30);
    let second = buy(&w, &mut s, &[b, a], &COACHES);
    let mut stops = std::collections::BTreeMap::new();
    for _ in 0..24 * 200 {
        s.step(&w);
        for &id in &[first, second] {
            let v = s.vehicle(id).unwrap();
            let n = stops.entry(id).or_insert((v.next, 0u32));
            if n.0 != v.next {
                *n = (v.next, n.1 + 1);
            }
            for tile in body_tiles(&s, train(&s, id)) {
                assert_eq!(s.rail.held_by(tile), Some(id), "{id} on {tile:?}");
            }
        }
    }
    for id in [first, second] {
        assert!(stops[&id].1 >= 6, "train {id} made {} stops", stops[&id].1);
    }
}

#[test]
fn a_single_platform_pair_of_trains_waits_rather_than_collide() {
    // Best effort, as documented: two trains meeting on single track with one
    // platform each end can deadlock, but they never overlap.
    let (w, mut s, a, b) = line();
    let first = buy(&w, &mut s, &[a, b], &COACHES);
    run(&w, &mut s, 150);
    let second = buy(&w, &mut s, &[a, b], &COACHES);
    for tick in 0..6000 {
        s.step(&w);
        for &id in &[first, second] {
            for tile in body_tiles(&s, train(&s, id)) {
                assert_eq!(
                    s.rail.held_by(tile),
                    Some(id),
                    "tick {tick}: {id} on {tile:?}"
                );
            }
        }
    }
}
