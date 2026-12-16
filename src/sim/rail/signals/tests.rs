use super::*;
use crate::sim::command::Command;
use crate::sim::company::PLAYER;
use crate::sim::rail::TrackKind;
use crate::world::World;

const NO_REVERSE: &dyn Fn(Tile) -> bool = &|_| false;

fn lay(r: &mut RailState, tiles: &[Tile]) {
    for w in tiles.windows(2) {
        r.link(w[0], w[1], 0, TrackKind::Heavy);
    }
}

fn row(r: &mut RailState, z: u32, xs: std::ops::RangeInclusive<u32>) {
    let t: Vec<Tile> = xs.map(|x| (x, z)).collect();
    lay(r, &t);
}

fn east(r: &RailState, z: u32, xs: std::ops::RangeInclusive<u32>) -> Vec<TrackNode> {
    let _ = r;
    xs.map(|x| ((x, z), Dir8::E)).collect()
}

/// A main line along z = 10 from x = 2 to 20.
fn line() -> RailState {
    let mut r = RailState::default();
    row(&mut r, 10, 2..=20);
    r
}

#[test]
fn no_signals_one_block() {
    let r = line();
    let b = r.blocks();
    assert_eq!(b.count(), 1);
    assert_eq!(b.tiles(0).len(), 19);
    assert_eq!(r.block_tiles((9, 10)).len(), 19);
    assert!(r.block_tiles((9, 11)).is_empty());
}

#[test]
fn a_signal_splits_a_line_in_two() {
    let mut r = line();
    r.set_signal(((10, 10), Dir8::E), SignalKind::Block);
    let b = r.blocks();
    assert_eq!(b.count(), 2);
    assert_eq!(b.id_of((9, 10)), Some(0));
    assert_eq!(
        b.id_of((10, 10)),
        Some(1),
        "the signal's tile is ahead of it"
    );
    assert_eq!(b.tiles(0).len(), 8);
    assert_eq!(b.tiles(1).len(), 11);
    // The same either way: the signal faces east, the cut is on the link.
    assert!(r.cut((9, 10), Dir8::E) && r.cut((10, 10), Dir8::W));
    assert!(!r.cut((10, 10), Dir8::E));
}

#[test]
fn signals_need_a_link_behind_and_a_way_on() {
    let mut r = line();
    assert!(r.signal_site(((5, 10), Dir8::E)));
    assert!(r.signal_site(((5, 10), Dir8::W)));
    assert!(!r.signal_site(((5, 10), Dir8::N)), "no link behind");
    assert!(
        !r.signal_site(((20, 10), Dir8::E)),
        "buffer stop: no way on"
    );
    assert!(!r.signal_site(((2, 10), Dir8::W)));
    assert!(!r.signal_site(((20, 10), Dir8::W)), "no link behind");
    assert!(r.signal_site(((19, 10), Dir8::E)));
    r.set_signal(((20, 10), Dir8::E), SignalKind::Block);
    assert_eq!(r.signals().count(), 0, "refused sites hold nothing");
}

/// A switch: main line z = 10 with a branch NE off (10, 10).
fn switch() -> RailState {
    let mut r = RailState::default();
    row(&mut r, 10, 4..=16);
    lay(&mut r, &[(10, 10), (11, 9), (12, 8), (13, 8), (14, 8)]);
    r
}

#[test]
fn a_junction_tile_is_in_one_block() {
    let mut r = switch();
    assert!(r.links((10, 10)).count_ones() == 3);
    // Signals before the switch on the stem, and on each leg after it.
    r.set_signal(((9, 10), Dir8::E), SignalKind::Path);
    r.set_signal(((11, 10), Dir8::E), SignalKind::Block);
    r.set_signal(((11, 9), Dir8::NE), SignalKind::Block);
    let b = r.blocks();
    let j = b.id_of((10, 10)).unwrap();
    // The junction's block holds the switch only: the stem tile before it
    // is cut off by the signal on (9, 10)... which stands on (9, 10) itself,
    // cutting its link to (8, 10) and leaving (9, 10) with the junction.
    let tiles = b.tiles(j);
    assert!(tiles.contains(&(10, 10)) && tiles.contains(&(9, 10)));
    assert!(!tiles.contains(&(11, 10)) && !tiles.contains(&(11, 9)));
    assert!(!tiles.contains(&(8, 10)));
    // Every tile belongs to exactly one block.
    let total: usize = (0..b.count()).map(|i| b.tiles(i).len()).sum();
    assert_eq!(total, r.tiles().count());
}

#[test]
fn blocks_across_a_diamond() {
    // Crossing at (10, 10): E-W straight and N-S straight.
    let mut r = RailState::default();
    row(&mut r, 10, 6..=14);
    let ns: Vec<Tile> = (6..=14).map(|z| (10, z)).collect();
    lay(&mut r, &ns);
    assert_eq!(r.blocks().count(), 1, "the diamond joins the lines");
    r.set_signal(((9, 10), Dir8::E), SignalKind::Block);
    r.set_signal(((10, 9), Dir8::S), SignalKind::Block);
    r.set_signal(((11, 10), Dir8::W), SignalKind::Block);
    r.set_signal(((10, 11), Dir8::N), SignalKind::Block);
    let b = r.blocks();
    // Four signals at the arms isolate the crossing tile ahead of each: all
    // four arms' inner tiles plus the crossing share one block.
    let c = b.id_of((10, 10)).unwrap();
    for t in [(9, 10), (11, 10), (10, 9), (10, 11)] {
        assert_eq!(b.id_of(t), Some(c), "{t:?}");
    }
    assert_eq!(b.tiles(c).len(), 5);
    // Four outer arms of 3 tiles each... 6..=8 and 12..=14 on both axes.
    assert_eq!(b.count(), 5);
}

#[test]
fn removing_track_drops_signals_and_unlinked_neighbours_lose_theirs() {
    let mut r = line();
    r.set_signal(((10, 10), Dir8::E), SignalKind::Block);
    r.set_signal(((10, 10), Dir8::W), SignalKind::Path);
    r.set_signal(((12, 10), Dir8::E), SignalKind::Block);
    assert_eq!(r.signals().count(), 3);
    r.remove((9, 10)); // (10, 10) loses the link west
    let left: Vec<_> = r.signals().map(|(n, _)| n).collect();
    assert_eq!(left, vec![((10, 10), Dir8::W), ((12, 10), Dir8::E)]);
    // (10,10)/W faces west and its link behind is east: still there.
    r.remove((11, 10)); // both remaining signals lose their link behind
    assert_eq!(r.signals().count(), 0);
}

#[test]
fn one_way_signals_refuse_trains_from_behind() {
    let mut r = line();
    r.set_signal(((10, 10), Dir8::E), SignalKind::Block);
    let fwd = east(&r, 10, 8..=12);
    assert!(r.try_reserve(1, &fwd).is_ok());
    r.release_all(1);
    let back: Vec<TrackNode> = (8..=12).rev().map(|x| ((x, 10), Dir8::W)).collect();
    assert_eq!(
        r.try_reserve(1, &back),
        Err(ReserveError::AgainstSignal { index: 3 })
    );
    assert_eq!(r.held().count(), 0, "a refusal holds nothing");
    // A second signal facing the other way lets trains through that way.
    r.set_signal(((9, 10), Dir8::W), SignalKind::Block);
    assert!(r.try_reserve(1, &back).is_ok());
}

#[test]
fn paths_must_follow_the_track() {
    let mut r = switch();
    let ok = [((8, 10), Dir8::E), ((9, 10), Dir8::E), ((10, 10), Dir8::E)];
    assert!(r.try_reserve(1, &ok).is_ok());
    let jump = [((8, 10), Dir8::E), ((10, 10), Dir8::E)];
    assert_eq!(
        r.try_reserve(2, &jump),
        Err(ReserveError::Disconnected { index: 1 })
    );
    // Into the branch from the switch's stem heading east is not allowed
    // (the curve points NE from heading E: allowed), but heading W is not.
    let branch = [((10, 10), Dir8::E), ((11, 9), Dir8::NE)];
    assert!(r.try_reserve(3, &branch).is_err(), "(10,10) is held by 1");
    r.release_all(1);
    assert!(r.try_reserve(3, &branch).is_ok());
    let from_branch_wrong = [((12, 8), Dir8::NE), ((13, 8), Dir8::E)];
    assert!(r.try_reserve(4, &from_branch_wrong).is_ok());
    let bad = [((12, 8), Dir8::NE), ((11, 9), Dir8::SW)];
    assert!(matches!(
        r.try_reserve(5, &bad),
        Err(ReserveError::Disconnected { .. })
    ));
    assert_eq!(r.try_reserve(5, &[]), Err(ReserveError::Empty));
    assert_eq!(
        r.try_reserve(5, &[((1, 1), Dir8::E)]),
        Err(ReserveError::Disconnected { index: 0 })
    );
}

#[test]
fn a_block_signal_reserves_the_whole_block() {
    let mut r = line();
    r.set_signal(((8, 10), Dir8::E), SignalKind::Block);
    r.set_signal(((14, 10), Dir8::E), SignalKind::Block);
    // Train 1 enters the middle block (x 8..=13) over the signal at 8.
    let p = east(&r, 10, 7..=8);
    assert_eq!(r.aspect(((8, 10), Dir8::E), Some(1)), Aspect::Green);
    assert_eq!(r.try_reserve(1, &p), Ok(6 + 1));
    assert_eq!(r.held_tiles(1).len(), 7, "x 7 plus the block x 8..=13");
    assert!(r.held_by((13, 10)) == Some(1));
    assert_eq!(r.aspect(((8, 10), Dir8::E), Some(2)), Aspect::Red);
    // A train behind can come up to the signal but not past it.
    assert!(r.try_reserve(2, &east(&r, 10, 6..=7)).is_err());
    assert_eq!(
        r.try_reserve(2, &east(&r, 10, 5..=6)),
        Ok(2),
        "x 5..=6 is the first block"
    );
    // After train 1 releases the block, 2 may follow (the first block, held
    // by 2 now, is x 2..=7: 7 is shared and 1 held it; release it too).
    r.release_all(1);
    assert_eq!(r.aspect(((8, 10), Dir8::E), Some(2)), Aspect::Green);
    assert!(r.try_reserve(2, &east(&r, 10, 7..=8)).is_ok());
    assert_eq!(r.held_tiles(2).len(), 9);
}

#[test]
fn path_signals_share_a_block() {
    // Two parallel passes through a block: a loop through a diamond.
    let mut r = RailState::default();
    row(&mut r, 10, 4..=16);
    let ns: Vec<Tile> = (4..=16).map(|z| (10, z)).collect();
    lay(&mut r, &ns);
    for (n, k) in [
        (((7, 10), Dir8::E), SignalKind::Path),
        (((10, 7), Dir8::S), SignalKind::Path),
    ] {
        r.set_signal(n, k);
    }
    // One train crosses west to east, another waits north of the diamond.
    let we = east(&r, 10, 6..=13);
    assert!(r.try_reserve(1, &we).is_ok());
    assert_eq!(r.held_tiles(1).len(), 8, "just its path, not the block");
    assert_eq!(r.aspect(((10, 7), Dir8::S), Some(2)), Aspect::Green);
    let ns_path: Vec<TrackNode> = (6..=9).map(|z| ((10, z), Dir8::S)).collect();
    assert!(
        r.try_reserve(2, &ns_path).is_ok(),
        "ends before the diamond"
    );
    let through: Vec<TrackNode> = (6..=13).map(|z| ((10, z), Dir8::S)).collect();
    assert_eq!(
        r.try_reserve(2, &through),
        Err(ReserveError::Held {
            tile: (10, 10),
            by: 1
        }),
        "the diamond is one tile and it is held"
    );
    // Once train 1 has cleared the diamond, 2 can cross.
    r.release(1, &[(6, 10), (7, 10), (8, 10), (9, 10), (10, 10)]);
    assert!(r.try_reserve(2, &through).is_ok());
    assert_eq!(r.held_by((10, 10)), Some(2));
    assert_eq!(r.held_by((11, 10)), Some(1));
}

#[test]
fn reversal_at_a_dead_end_is_covered() {
    let mut r = line();
    let there: Vec<TrackNode> = vec![
        ((18, 10), Dir8::E),
        ((19, 10), Dir8::E),
        ((20, 10), Dir8::E),
        ((20, 10), Dir8::W),
        ((19, 10), Dir8::W),
        ((18, 10), Dir8::W),
    ];
    assert_eq!(r.try_reserve(1, &there), Ok(3));
    // Another train can't turn round into the same stub.
    assert!(r.try_reserve(2, &[((20, 10), Dir8::E)]).is_err());
    r.release_all(1);
    // Mid-line reversal is refused, and so is turning to a wrong heading.
    let mid = [((10, 10), Dir8::E), ((10, 10), Dir8::W)];
    assert_eq!(
        r.try_reserve(1, &mid),
        Err(ReserveError::Disconnected { index: 1 })
    );
    assert!(r.try_reserve_with(1, &mid, &|t| t == (10, 10)).is_ok());
    assert_eq!(
        r.try_reserve_with(1, &there, NO_REVERSE),
        Err(ReserveError::Disconnected { index: 3 })
    );
    let wrong = [((20, 10), Dir8::E), ((20, 10), Dir8::N)];
    assert!(r.try_reserve(1, &wrong).is_err());
    assert_eq!(
        RailState::reversed(((20, 10), Dir8::E)),
        ((20, 10), Dir8::W)
    );
}

#[test]
fn reservation_is_atomic_and_release_is_selective() {
    let mut r = line();
    assert_eq!(r.try_reserve(1, &east(&r, 10, 10..=12)), Ok(3));
    assert_eq!(r.try_reserve(1, &east(&r, 10, 10..=14)), Ok(2), "only new");
    // Overlap with 1 fails whole: 2 gets nothing even of its free tiles.
    let p = east(&r, 10, 15..=16);
    assert!(r.try_reserve(2, &p).is_ok());
    let q = east(&r, 10, 14..=17);
    assert_eq!(
        r.try_reserve(2, &q),
        Err(ReserveError::Held {
            tile: (14, 10),
            by: 1
        })
    );
    assert_eq!(r.held_tiles(2), vec![(15, 10), (16, 10)]);
    r.release(2, &[(10, 10), (15, 10)]); // 10 isn't 2's
    assert_eq!(r.held_by((10, 10)), Some(1));
    assert_eq!(r.held_by((15, 10)), None);
    assert_eq!(r.release_all(1), 5);
}

#[test]
fn saves_round_trip_and_old_saves_load() {
    let mut r = line();
    r.set_signal(((10, 10), Dir8::E), SignalKind::Path);
    r.try_reserve(7, &east(&r, 10, 3..=5)).unwrap();
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("\"signals\""), "{json}");
    let back: RailState = serde_json::from_str(&json).unwrap();
    assert_eq!(back, r);
    // Old saves: no signals key at all.
    let old: RailState = serde_json::from_str(r#"{"tracks":[[5,6,4,2,"heavy"]]}"#).unwrap();
    assert_eq!(old.signals().count(), 0);
    // And a save with nothing on it writes no key.
    let plain = serde_json::to_string(&line()).unwrap();
    assert!(!plain.contains("signals"));
}

#[test]
fn signal_commands_cost_and_refuse() {
    let w = World::flat(1, 5, 0);
    let mut s = Sim::new(&w, 0);
    s.houses.clear();
    s.after_load();
    let path: Vec<Tile> = (10..=20).map(|x| (x, 30)).collect();
    let cmd = Command::BuildTrack {
        path,
        kind: TrackKind::Heavy,
    };
    s.apply(&w, PLAYER, &cmd).unwrap();
    let place = |kind| Command::PlaceSignal {
        tile: (15, 30),
        heading: Dir8::E,
        kind,
    };
    let before = s.company(PLAYER).money;
    let paid = s.apply(&w, PLAYER, &place(SignalKind::Block)).unwrap();
    assert_eq!(paid, s.price(Price::Signal(SignalKind::Block)));
    assert_eq!(s.company(PLAYER).money, before - paid);
    assert_eq!(s.rail.signal(((15, 30), Dir8::E)), Some(SignalKind::Block));
    assert!(s.apply(&w, PLAYER, &place(SignalKind::Block)).is_err());
    // Upgrading to a path signal replaces it.
    s.apply(&w, PLAYER, &place(SignalKind::Path)).unwrap();
    assert_eq!(s.rail.signal(((15, 30), Dir8::E)), Some(SignalKind::Path));
    // No signal beside the track, nor facing a link that isn't there.
    let nowhere = Command::PlaceSignal {
        tile: (15, 31),
        heading: Dir8::E,
        kind: SignalKind::Block,
    };
    assert!(s.apply(&w, PLAYER, &nowhere).is_err());
    let sideways = Command::PlaceSignal {
        tile: (15, 30),
        heading: Dir8::N,
        kind: SignalKind::Block,
    };
    assert!(s.apply(&w, PLAYER, &sideways).is_err());
    // A rival can't touch it.
    let rm = Command::RemoveSignal {
        tile: (15, 30),
        heading: Dir8::E,
    };
    assert!(s.apply(&w, 1, &rm).is_err());
    let paid = s.apply(&w, PLAYER, &rm).unwrap();
    assert_eq!(paid, s.price(Price::SignalRemove));
    assert!(s.apply(&w, PLAYER, &rm).is_err(), "nothing left to remove");
    // Lifting the track takes its signals.
    s.apply(&w, PLAYER, &place(SignalKind::Block)).unwrap();
    let lift = Command::RemoveTrack {
        tiles: vec![(15, 30)],
    };
    s.apply(&w, PLAYER, &lift).unwrap();
    assert_eq!(s.rail.signals().count(), 0);
}

/// A small xorshift, so the property tests need no crate and are repeatable.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A grid of lines with diagonal links: rows z = 4, 8, 12 and columns
/// x = 4, 8, 12 crossing as diamonds, with a few switches and dead ends.
fn lattice() -> RailState {
    let mut r = RailState::default();
    for z in [4, 8, 12] {
        row(&mut r, z, 3..=13);
    }
    for x in [4, 8, 12] {
        let c: Vec<Tile> = (3..=13).map(|z| (x, z)).collect();
        lay(&mut r, &c);
    }
    // Branches off the lattice, ending in dead ends.
    lay(&mut r, &[(6, 4), (7, 5), (8, 6)]);
    lay(&mut r, &[(10, 8), (11, 9), (12, 10)]);
    r
}

/// A random walk from a node along the track, turning round at dead ends.
fn walk(r: &RailState, rng: &mut Rng, from: TrackNode, len: usize) -> Vec<TrackNode> {
    let mut path = vec![from];
    for _ in 0..len {
        let (t, h) = *path.last().unwrap();
        let exits: Vec<Dir8> = r.exits(t, h).collect();
        if exits.is_empty() {
            if r.dead_end(t) {
                path.push(RailState::reversed((t, h)));
                continue;
            }
            break;
        }
        let l = exits[rng.below(exits.len())];
        let (dx, dz) = l.offset();
        path.push((((t.0 as i64 + dx) as u32, (t.1 as i64 + dz) as u32), l));
    }
    path
}

fn random_nodes(r: &RailState) -> Vec<TrackNode> {
    r.tiles()
        .flat_map(|(t, k)| Dir8::in_bits(k.links).map(move |d| (t, d.opposite())))
        .collect()
}

#[test]
fn random_reservations_never_overlap() {
    for seed in 1..=20u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut r = lattice();
        // Random signals of both kinds on random sites, some paired.
        let nodes = random_nodes(&r);
        for _ in 0..30 {
            let n = nodes[rng.below(nodes.len())];
            let k = if rng.below(2) == 0 {
                SignalKind::Block
            } else {
                SignalKind::Path
            };
            r.set_signal(n, k);
        }
        // Model: what each train should hold, kept apart from the state.
        let mut model: BTreeMap<TrainId, BTreeSet<Tile>> = BTreeMap::new();
        for _ in 0..400 {
            let train = 1 + rng.below(6) as TrainId;
            match rng.below(5) {
                0 => {
                    let held = r.held_tiles(train);
                    if !held.is_empty() {
                        let n = 1 + rng.below(held.len());
                        let drop: Vec<Tile> = held[..n].to_vec();
                        r.release(train, &drop);
                        for t in drop {
                            model.get_mut(&train).unwrap().remove(&t);
                        }
                    }
                }
                1 => {
                    r.release_all(train);
                    model.remove(&train);
                }
                _ => {
                    let from = nodes[rng.below(nodes.len())];
                    let len = 1 + rng.below(25);
                    let path = walk(&r, &mut rng, from, len);
                    let need = r.needed(&path, &|t| r.dead_end(t));
                    let res = r.try_reserve(train, &path);
                    match (&need, &res) {
                        (Ok(need), Ok(_)) => {
                            // Nobody else held any of it before.
                            for (other, tiles) in &model {
                                if *other != train {
                                    assert!(need.is_disjoint(tiles), "seed {seed}");
                                }
                            }
                            model.entry(train).or_default().extend(need.iter().copied());
                        }
                        (Ok(need), Err(ReserveError::Held { tile, by })) => {
                            assert!(need.contains(tile) && *by != train);
                            assert!(model.get(by).is_some_and(|s| s.contains(tile)));
                        }
                        (Err(a), Err(b)) => assert_eq!(a, b),
                        other => panic!("seed {seed}: {other:?}"),
                    }
                }
            }
            // The invariants: the state matches the model and no tile has
            // two holders.
            let mut seen = BTreeSet::new();
            for (t, tr) in r.held() {
                assert!(seen.insert(t), "tile held twice");
                assert!(model[&tr].contains(&t), "seed {seed}: {t:?} unexpected");
            }
            let total: usize = model.values().map(|s| s.len()).sum();
            assert_eq!(total, seen.len(), "seed {seed}");
        }
    }
}

#[test]
fn a_granted_path_only_crosses_signals_the_right_way_and_whole_blocks() {
    for seed in 1..=10u64 {
        let mut rng = Rng(seed * 7919 + 3);
        let mut r = lattice();
        let nodes = random_nodes(&r);
        for _ in 0..25 {
            r.set_signal(nodes[rng.below(nodes.len())], SignalKind::Block);
        }
        for i in 0..200 {
            let from = nodes[rng.below(nodes.len())];
            let path = walk(&r, &mut rng, from, 30);
            r.release_all(1);
            if r.try_reserve(1, &path).is_err() {
                continue;
            }
            for w in path.windows(2) {
                let ((t, _), (n, l)) = (w[0], w[1]);
                if t == n {
                    continue;
                }
                if r.cut(t, l) {
                    assert_eq!(r.signal(w[1]), Some(SignalKind::Block), "case {i}");
                    for b in r.block_tiles(n) {
                        assert_eq!(r.held_by(b), Some(1), "block entered whole, case {i}");
                    }
                }
            }
            for &(t, _) in &path {
                assert_eq!(r.held_by(t), Some(1));
            }
        }
    }
}

#[test]
fn blocks_partition_the_network_and_follow_signals() {
    for seed in 1..=10u64 {
        let mut rng = Rng(seed * 104_729);
        let mut r = lattice();
        let nodes = random_nodes(&r);
        let total = r.tiles().count();
        let mut last = 1;
        for _ in 0..40 {
            r.set_signal(nodes[rng.below(nodes.len())], SignalKind::Block);
            let b = r.blocks();
            let sum: usize = (0..b.count()).map(|i| b.tiles(i).len()).sum();
            assert_eq!(sum, total, "a partition");
            assert!(b.count() >= last, "signals never merge blocks");
            last = b.count();
            // Neighbouring tiles joined by an uncut link share a block;
            // across a cut they may still share one (a loop) but a tile's
            // block contains everything reachable without crossing a cut.
            for (t, k) in r.tiles() {
                for d in Dir8::in_bits(k.links) {
                    if !r.cut(t, d)
                        && let Some(n) = neighbour(t, d)
                    {
                        assert_eq!(b.id_of(t), b.id_of(n));
                    }
                }
            }
        }
    }
}

#[test]
fn exits_are_deterministic_and_reserve_order_does_not_matter_for_state() {
    let mut a = lattice();
    let mut b = lattice();
    let p1 = east(&a, 4, 3..=6);
    let p2 = east(&a, 8, 3..=6);
    a.try_reserve(1, &p1).unwrap();
    a.try_reserve(2, &p2).unwrap();
    b.try_reserve(2, &p2).unwrap();
    b.try_reserve(1, &p1).unwrap();
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
}
