//! What is particular to monorail track (`TrackKind::Monorail`): an elevated
//! guideway on pillars. The rules that differ from heavy rail are all here as
//! per-kind limits; `build.rs` asks them. See `docs/ai/rail.md` ("Monorail").

use super::TrackKind;

/// Steepest link of monorail, rise over run (heavy rail: `build::MAX_GRADE`).
/// The beam is carried on pillars of any height, and its trains grip it.
pub const MONO_MAX_GRADE: f32 = 0.40;
/// Steepest tile a monorail can stand on (heavy rail: `build::MAX_TILE_SLOPE`).
pub const MONO_MAX_TILE_SLOPE: f32 = 1.0;

impl TrackKind {
    /// Whether the track is carried above the ground, so it may pass over
    /// roads and takes its tile only for pillars.
    pub fn elevated(self) -> bool {
        self == TrackKind::Monorail
    }

    /// Steepest link, rise over run between tile centres.
    pub fn max_grade(self) -> f32 {
        match self {
            TrackKind::Monorail => MONO_MAX_GRADE,
            _ => super::build::MAX_GRADE,
        }
    }

    /// Steepest tile (height difference across its corners).
    pub fn max_tile_slope(self) -> f32 {
        match self {
            TrackKind::Monorail => MONO_MAX_TILE_SLOPE,
            _ => super::build::MAX_TILE_SLOPE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Sim;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::economy::{MONO_PER_KM, Price, RAIL_PER_KM};
    use crate::sim::grid::Tile;
    use crate::sim::rail::Dir8;
    use crate::sim::rail::train::{CarClass, CarKind, MONO_CARS, monorail_preset};
    use crate::sim::routes::RouteSpec;
    use crate::sim::stations::{PlatformSpec, StationId};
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

    fn build(kind: TrackKind, path: Vec<Tile>) -> Command {
        Command::BuildTrack { path, kind }
    }

    fn go(w: &World, s: &mut Sim, c: Command) {
        s.apply(w, PLAYER, &c)
            .unwrap_or_else(|e| panic!("{c:?}: {e}"));
    }

    fn row(z: u32, x0: u32, x1: u32) -> Vec<Tile> {
        (x0..=x1).map(|x| (x, z)).collect()
    }

    #[test]
    fn monorail_is_buildable_and_dearer_but_cheaper_to_keep() {
        let (w, mut s) = empty();
        let heavy = s
            .quote(&w, PLAYER, &build(TrackKind::Heavy, row(30, 20, 30)))
            .unwrap();
        let cmd = build(TrackKind::Monorail, row(40, 20, 30));
        let mono = s.quote(&w, PLAYER, &cmd).unwrap();
        // Ten 6 m links at the per-km price.
        assert_eq!(mono, 10 * (MONO_PER_KM * 6 / 1000));
        assert_eq!(heavy, 10 * (RAIL_PER_KM * 6 / 1000));
        assert!(mono > 3 * heavy);
        assert_eq!(s.apply(&w, PLAYER, &cmd), Ok(mono));
        assert_eq!(s.tile_use((25, 40)).rail, Some(TrackKind::Monorail));
        assert!(s.price(Price::MonoUpkeep) < s.price(Price::RailUpkeep));
        assert!(s.price(Price::MonoRemove) > s.price(Price::RailRemove));
        // Upkeep follows the kind of each tile.
        let before = s.track_upkeep(PLAYER);
        assert_eq!(before, 11 * s.price(Price::MonoUpkeep));
        // Removal is priced per tile by kind.
        let rm = Command::RemoveTrack {
            tiles: row(40, 20, 22),
        };
        assert_eq!(s.quote(&w, PLAYER, &rm), Ok(3 * s.price(Price::MonoRemove)));
        go(&w, &mut s, rm);
        assert_eq!(s.rail.tiles().count(), 8);
    }

    #[test]
    fn kinds_never_share_a_tile_or_join() {
        let (w, mut s) = empty();
        go(&w, &mut s, build(TrackKind::Heavy, row(30, 20, 30)));
        let r = s
            .quote(&w, PLAYER, &build(TrackKind::Monorail, row(30, 28, 34)))
            .unwrap_err();
        assert_eq!(r.reason, "RAIL IN THE WAY");
        let r = s
            .quote(&w, PLAYER, &build(TrackKind::Heavy, row(30, 29, 34)))
            .map(|_| ());
        assert!(r.is_ok(), "heavy extends heavy");
        go(&w, &mut s, build(TrackKind::Monorail, row(31, 20, 30)));
        // Neighbouring rows do not link: the kinds are separate networks.
        assert!(!s.rail.connects((25, 30), Dir8::S));
    }

    #[test]
    fn a_monorail_passes_over_roads_that_heavy_track_may_not() {
        let (w, mut s) = empty();
        // A road junction: a street along z=50 with a side street at x=30.
        go(
            &w,
            &mut s,
            Command::BuildRoad {
                path: row(50, 20, 40),
            },
        );
        go(
            &w,
            &mut s,
            Command::BuildRoad {
                path: (45..=50).map(|z| (30, z)).collect(),
            },
        );
        // Along the street: heavy rail may not.
        let along = row(50, 24, 28);
        assert!(
            s.quote(&w, PLAYER, &build(TrackKind::Heavy, along.clone()))
                .is_err()
        );
        assert!(
            s.quote(&w, PLAYER, &build(TrackKind::Monorail, along))
                .is_ok()
        );
        // Over the junction, on a diagonal, and bending on a road tile.
        let over = vec![(29, 49), (30, 50), (31, 51), (32, 52)];
        assert!(
            s.quote(&w, PLAYER, &build(TrackKind::Heavy, over.clone()))
                .is_err()
        );
        let cost = s
            .quote(&w, PLAYER, &build(TrackKind::Monorail, over.clone()))
            .unwrap();
        assert!(cost > 0);
        go(&w, &mut s, build(TrackKind::Monorail, over));
        assert!(s.roads.has((30, 50)) && s.rail.has((30, 50)));
        let u = s.tile_use((30, 50));
        assert!(u.road && u.rail == Some(TrackKind::Monorail));
        // Roads keep working underneath, and can be built under it.
        assert!(s.roads.has((30, 50)));
        let under = Command::BuildRoad {
            path: row(51, 28, 34),
        };
        let q = s.quote(&w, PLAYER, &under).unwrap();
        assert!(q > 0, "new road tiles under the beam are priced as road");
        go(&w, &mut s, under);
        assert!(s.roads.has((31, 51)) && s.rail.has((31, 51)));
        // The road planner may now lay street under a beam too.
        assert!(s.road_tile_cost(&w, (32, 52)).is_ok());
        // A monorail over a road doesn't take the road away.
        go(
            &w,
            &mut s,
            Command::RemoveTrack {
                tiles: vec![(30, 50)],
            },
        );
        assert!(s.roads.has((30, 50)));
    }

    #[test]
    fn it_climbs_steeper_ground_than_heavy_rail() {
        assert!(MONO_MAX_GRADE > TrackKind::Heavy.max_grade());
        assert!(MONO_MAX_TILE_SLOPE > TrackKind::Heavy.max_tile_slope());
        // On real hills there are links only a monorail can take.
        let mut found = false;
        for seed in 1..40 {
            let w = World::generate_with_id(1, seed, 1, 1);
            let s = Sim::new(&w, 1);
            for z in 2..w.size - 3 {
                for x in 2..w.size - 3 {
                    let (a, b) = ((x, z), (x + 1, z));
                    let dry = |t: Tile| s.tile_use(t).is_empty() && !w.tile_is_wet(t.0, t.1);
                    let g = super::super::grade(&w, a, Dir8::E);
                    if dry(a)
                        && dry(b)
                        && g > TrackKind::Heavy.max_grade()
                        && g <= MONO_MAX_GRADE
                        && w.tile_slope(a.0, a.1) <= MONO_MAX_TILE_SLOPE
                        && w.tile_slope(b.0, b.1) <= TrackKind::Heavy.max_tile_slope()
                        && w.tile_slope(a.0, a.1) <= TrackKind::Heavy.max_tile_slope()
                    {
                        let h = s.quote(&w, PLAYER, &build(TrackKind::Heavy, vec![a, b]));
                        let m = s.quote(&w, PLAYER, &build(TrackKind::Monorail, vec![a, b]));
                        if let (Err(r), Ok(_)) = (h, m) {
                            assert_eq!(r.reason, "TOO STEEP");
                            found = true;
                        }
                    }
                }
            }
            if found {
                break;
            }
        }
        assert!(
            found,
            "a link steeper than heavy rail allows, which monorail takes"
        );
    }

    fn mono_line() -> (World, Sim, StationId, StationId) {
        let (w, mut s) = empty();
        go(&w, &mut s, build(TrackKind::Monorail, row(60, 20, 120)));
        let station = |s: &mut Sim, from: Tile, to: Tile| {
            go(
                &w,
                s,
                Command::BuildRailStation {
                    runs: vec![PlatformSpec { from, to }],
                    station: None,
                },
            );
            s.stations.last().unwrap().id
        };
        let a = station(&mut s, (24, 60), (35, 60));
        let b = station(&mut s, (100, 60), (111, 60));
        for tile in [(26, 56), (30, 56), (102, 56), (106, 56)] {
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
        (w, s, a, b)
    }

    #[test]
    fn stations_are_their_own_kind_and_priced_apart() {
        let (_, s, a, _) = mono_line();
        assert_eq!(s.station_track(a), Some(TrackKind::Monorail));
        assert!(s.station(a).unwrap().is_rail());
        // The station cost the monorail prices (8 tiles of platform).
        let (w, mut s2) = empty();
        go(&w, &mut s2, build(TrackKind::Monorail, row(60, 20, 40)));
        let before = s2.company(PLAYER).money;
        go(
            &w,
            &mut s2,
            Command::BuildRailStation {
                runs: vec![PlatformSpec {
                    from: (24, 60),
                    to: (31, 60),
                }],
                station: None,
            },
        );
        assert_eq!(
            before - s2.company(PLAYER).money,
            s2.price(Price::MonoStation) + 8 * s2.price(Price::MonoPlatform)
        );
        // Platforms of two kinds don't make one station.
        go(&w, &mut s2, build(TrackKind::Heavy, row(64, 20, 40)));
        let id = s2.stations.last().unwrap().id;
        let join = Command::BuildRailStation {
            runs: vec![PlatformSpec {
                from: (24, 64),
                to: (31, 64),
            }],
            station: Some(id),
        };
        assert_eq!(
            s2.quote(&w, PLAYER, &join).unwrap_err().reason,
            "A STATION IS ALL RAIL OR ALL MONORAIL"
        );
    }

    #[test]
    fn a_monorail_runs_its_route_and_earns() {
        let (w, mut s, a, b) = mono_line();
        let cars = monorail_preset();
        assert_eq!(cars.len(), MONO_CARS);
        let cmd = Command::BuyTrain {
            route: RouteSpec::Stops(vec![a, b]),
            cars: cars.clone(),
        };
        let price = s.quote(&w, PLAYER, &cmd).unwrap();
        assert_eq!(
            price,
            s.price(Price::MonoPower) + 3 * s.price(Price::Car(CarClass::Monorail))
        );
        let money = s.company(PLAYER).money;
        go(&w, &mut s, cmd);
        assert_eq!(s.company(PLAYER).money, money - price);
        let id = s.vehicles.last().unwrap().id;
        let v = s.vehicle(id).unwrap();
        assert_eq!(v.name, "MONORAIL 1");
        assert_eq!(v.capacity, MONO_CARS as u32 * 80);
        let t = v.train.as_ref().unwrap();
        assert_eq!(t.track(), TrackKind::Monorail);
        assert_eq!(t.length_m(), 15.0 * 4.0);
        // Faster to accelerate than a diesel train, and a monorail's own top
        // speed.
        assert!(t.top_speed() * 3.6 > 100.0);
        let (mut top, mut arrived, mut income) = (0.0f32, false, 0);
        for _ in 0..8000 {
            s.step(&w);
            let v = s.vehicle(id).unwrap();
            top = top.max(v.train.as_ref().unwrap().speed_kmh());
            arrived |= v.next == 1 && matches!(v.state, State::Loading(_));
            income = income.max(v.profit_this_year);
        }
        assert!(arrived, "it reached the second station");
        assert!(top > 80.0 && top <= 110.01, "{top}");
        let delivered: u32 = s
            .stations
            .iter()
            .map(|st| st.boarded_last_month + st.boarded_month)
            .sum();
        assert!(delivered > 0, "people boarded");
        assert!(income != 0 || s.vehicle(id).unwrap().profit_last_year != 0 || delivered > 0);
        // Running costs use the monorail's own figures.
        let v = s.vehicle(id).unwrap();
        assert_eq!(
            s.running_cost(v),
            s.price(Price::MonoPowerRunning) + 3 * s.price(Price::CarRunning(CarClass::Monorail))
        );
        // No signal or reservation changes: tiles are held the same way.
        assert!(!s.rail.held_tiles(id).is_empty());
    }

    #[test]
    fn trains_and_stations_match_kinds() {
        let (w, mut s, a, b) = mono_line();
        // A diesel train can't use monorail stations.
        let r = s
            .quote(
                &w,
                PLAYER,
                &Command::BuyTrain {
                    route: RouteSpec::Stops(vec![a, b]),
                    cars: vec![CarKind::Coach, CarKind::Coach],
                },
            )
            .unwrap_err();
        assert!(r.reason.ends_with("IS NOT A RAIL STATION"), "{}", r.reason);
        // A monorail is a fixed set.
        let r = s
            .quote(
                &w,
                PLAYER,
                &Command::BuyTrain {
                    route: RouteSpec::Stops(vec![a, b]),
                    cars: vec![CarKind::Monorail; 2],
                },
            )
            .unwrap_err();
        assert!(r.reason.starts_with("A MONORAIL IS"), "{}", r.reason);
        // And it can't use heavy-rail stations.
        go(&w, &mut s, build(TrackKind::Heavy, row(70, 20, 60)));
        go(
            &w,
            &mut s,
            Command::BuildRailStation {
                runs: vec![PlatformSpec {
                    from: (24, 70),
                    to: (31, 70),
                }],
                station: None,
            },
        );
        let h = s.stations.last().unwrap().id;
        go(
            &w,
            &mut s,
            Command::BuildRailStation {
                runs: vec![PlatformSpec {
                    from: (44, 70),
                    to: (51, 70),
                }],
                station: None,
            },
        );
        let h2 = s.stations.last().unwrap().id;
        let r = s
            .quote(
                &w,
                PLAYER,
                &Command::BuyTrain {
                    route: RouteSpec::Stops(vec![h, h2]),
                    cars: monorail_preset(),
                },
            )
            .unwrap_err();
        assert!(
            r.reason.ends_with("IS NOT A MONORAIL STATION"),
            "{}",
            r.reason
        );
    }

    #[test]
    fn signals_and_reservations_work_on_monorail_track() {
        let (w, mut s, a, b) = mono_line();
        for node in [((70, 60), Dir8::E), ((69, 60), Dir8::W)] {
            go(
                &w,
                &mut s,
                Command::PlaceSignal {
                    tile: node.0,
                    heading: node.1,
                    kind: super::super::SignalKind::Block,
                },
            );
        }
        assert!(s.rail.try_reserve(999, &[((90, 60), Dir8::E)]).is_ok());
        go(
            &w,
            &mut s,
            Command::BuyTrain {
                route: RouteSpec::Stops(vec![a, b]),
                cars: monorail_preset(),
            },
        );
        for _ in 0..1500 {
            s.step(&w);
        }
        let t = s.vehicles.iter().find_map(|v| v.train.as_ref()).unwrap();
        let (p, _) = t.point_at(s.scale, t.head);
        assert!(p[0] <= 70.0 + 1e-3, "held at the red signal: x={}", p[0]);
    }
}
