//! Planning new track: straight-and-diagonal lines for the drag tool, and a
//! search over open land (like `plan_road`) for the rivals, agents and dev
//! tools. Both return tile paths for `Command::BuildTrack`; the command's
//! quote has the final word.

use super::build::MAX_GRADE;
use super::graph::octile_m;
use super::{Dir8, crossing_diagonal, grade, links_valid, step8};
use crate::sim::Sim;
use crate::sim::company::CompanyId;
use crate::sim::grid::Tile;
use crate::sim::path::{Graph, SearchLimit, astar_bounded, cap_for};
use crate::world::{Scale, World};

/// The one or two ways to lay track from `a` to `b` as one straight run and
/// one diagonal run (the only lines that need no more than one 45 degree
/// turn): diagonal first, then straight first.
pub fn track_lines(a: Tile, b: Tile) -> Vec<Vec<Tile>> {
    let (dx, dz) = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
    let diag = dx.abs().min(dz.abs());
    let straight = dx.abs().max(dz.abs()) - diag;
    let (sx, sz) = (dx.signum(), dz.signum());
    let (ox, oz) = if dx.abs() >= dz.abs() {
        (sx, 0)
    } else {
        (0, sz)
    };
    let walk = |first: (i64, i64, i64), second: (i64, i64, i64)| {
        let mut path = vec![a];
        let (mut x, mut z) = (a.0 as i64, a.1 as i64);
        for (n, ddx, ddz) in [first, second] {
            for _ in 0..n {
                x += ddx;
                z += ddz;
                path.push((x as u32, z as u32));
            }
        }
        path
    };
    let d = (diag, sx, sz);
    let s = (straight, ox, oz);
    if diag == 0 || straight == 0 {
        vec![walk(d, s)]
    } else {
        vec![walk(d, s), walk(s, d)]
    }
}

/// Relative costs for the planner, per tile of link length (x10, so a
/// diagonal is 14): new track, and running along track already there.
const NEW: u32 = 10;
const REUSE: u32 = 3;
/// Extra for a curve, for each unit of tile slope, and for each unit of grade.
const CURVE: u32 = 4;
const SLOPE: u32 = 20;
const GRADE: u32 = 60;

/// Heading value for the start and goal nodes (no heading).
const ANY: u8 = 8;

/// Open land as a search graph for new track. Nodes are (tile, heading), so
/// every turn is a gentle one; steps onto unbuildable land are not edges.
struct TrackPlanGraph<'a> {
    sim: &'a Sim,
    world: &'a World,
    company: CompanyId,
    goal: Tile,
}

/// Length of a link in tenths of a tile.
fn tenths(d: Dir8) -> u32 {
    if d.diagonal() { 14 } else { 10 }
}

impl TrackPlanGraph<'_> {
    /// What laying a new link from `t` towards `l` costs per tile of length,
    /// or `None` if it can't be laid.
    fn new_link(&self, t: Tile, l: Dir8, n: Tile) -> Option<u32> {
        let (sim, world) = (self.sim, self.world);
        sim.track_tile_cost(world, self.company, n).ok()?;
        let links = sim.rail.links(n);
        if links != 0 && (n != self.goal || !links_valid(links | l.opposite().bit())) {
            return None;
        }
        if sim.roads.has(n) {
            // Level crossing: straight across a road at right angles, and
            // never ending on it.
            let road = sim.roads.links(n);
            let along = Dir8::in_bits(road_bits_as_dir8(road)).any(|r| r != l && r != l.opposite());
            if l.diagonal() || along || n == self.goal || links != 0 {
                return None;
            }
        }
        let g = grade(world, t, l);
        if g > MAX_GRADE {
            return None;
        }
        if let Some((c, cd)) = crossing_diagonal(t, l)
            && sim.rail.connects(c, cd)
        {
            return None;
        }
        let slope = world.tile_slope(n.0, n.1);
        Some(NEW + (slope * SLOPE as f32) as u32 + (g * GRADE as f32) as u32)
    }
}

/// Road link bits (`Dir::bit`) as `Dir8` bits.
fn road_bits_as_dir8(road: u8) -> u8 {
    use crate::sim::grid::Dir;
    Dir::ALL
        .into_iter()
        .filter(|d| road & d.bit() != 0)
        .map(|d| Dir8::from_dir(d).bit())
        .fold(0, |a, b| a | b)
}

impl Graph for TrackPlanGraph<'_> {
    type Node = (Tile, u8);

    fn edges(&self, (t, h): (Tile, u8), out: &mut Vec<((Tile, u8), u32)>) {
        let sim = self.sim;
        let links = sim.rail.links(t);
        let on_road = sim.roads.has(t) && h != ANY;
        let headings;
        let candidates: &[Dir8] = if h == ANY {
            if t == self.goal {
                return;
            }
            // Leaving the start: any way that fits its track, if it has some.
            &Dir8::ALL
        } else {
            let hd = Dir8::ALL[h as usize];
            headings = [hd, hd.rotate(-1), hd.rotate(1)];
            if on_road { &headings[..1] } else { &headings }
        };
        let follow_only = links != 0 && h != ANY;
        for &l in candidates {
            if h == ANY && links != 0 && links & l.bit() == 0 && !links_valid(links | l.bit()) {
                continue;
            }
            let Some(n) = step8(t, l, sim.size) else {
                continue;
            };
            let turn = if h != ANY && l as u8 != h { CURVE } else { 0 };
            let cost = if sim.rail.connects(t, l) {
                REUSE * tenths(l) / 10
            } else if follow_only {
                continue;
            } else {
                match self.new_link(t, l, n) {
                    Some(c) => c * tenths(l) / 10,
                    None => continue,
                }
            };
            let next = if n == self.goal { ANY } else { l as u8 };
            out.push(((n, next), cost + turn));
        }
    }

    /// Weighted: much faster, and the result is still a sensible line.
    fn estimate(&self, (t, _): (Tile, u8), (goal, _): (Tile, u8)) -> u32 {
        // Octile distance in tenths of a tile, at most new-track cost.
        let tenths = octile_m(
            Scale {
                metres_per_tile: 10.0,
            },
            t,
            goal,
        );
        tenths * NEW * 8 / 100
    }
}

impl Sim {
    /// Tiles for new track from `from` to `to` (both included) for `company`:
    /// gentle curves only, avoiding water, buildings, steep ground and others'
    /// track, crossing roads only straight at right angles, and following the
    /// company's own track where it can. `None` if there is no way.
    pub fn plan_track(
        &self,
        world: &World,
        company: CompanyId,
        from: Tile,
        to: Tile,
    ) -> Option<Vec<Tile>> {
        self.plan_track_with_limit(world, company, from, to, cap_for(self.size, 300_000))
            .ok()
            .flatten()
    }

    /// A small search for live previews. A longer detour can be searched on release.
    pub(crate) fn preview_track(
        &self,
        world: &World,
        company: CompanyId,
        from: Tile,
        to: Tile,
    ) -> Result<Option<Vec<Tile>>, SearchLimit> {
        self.plan_track_with_limit(world, company, from, to, 4_000)
    }

    fn plan_track_with_limit(
        &self,
        world: &World,
        company: CompanyId,
        from: Tile,
        to: Tile,
        max_expanded: u32,
    ) -> Result<Option<Vec<Tile>>, SearchLimit> {
        if from == to
            || [from, to]
                .into_iter()
                .any(|t| self.track_tile_cost(world, company, t).is_err())
        {
            return Ok(None);
        }
        let g = TrackPlanGraph {
            sim: self,
            world,
            company,
            goal: to,
        };
        let path = astar_bounded(&g, (from, ANY), (to, ANY), max_expanded)?;
        Ok(path.map(|nodes| nodes.into_iter().map(|(t, _)| t).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::rail::TrackKind;

    #[test]
    fn lines_are_one_straight_and_one_diagonal_run() {
        let ls = track_lines((0, 0), (5, 2));
        assert_eq!(ls.len(), 2);
        assert_eq!(ls[0], vec![(0, 0), (1, 1), (2, 2), (3, 2), (4, 2), (5, 2)]);
        assert_eq!(ls[1], vec![(0, 0), (1, 0), (2, 0), (3, 0), (4, 1), (5, 2)]);
        assert_eq!(track_lines((4, 4), (4, 0)).len(), 1);
        assert_eq!(
            track_lines((4, 4), (1, 7)),
            vec![vec![(4, 4), (3, 5), (2, 6), (1, 7)]]
        );
        for l in track_lines((9, 3), (2, 8)) {
            assert_eq!((l[0], *l.last().unwrap()), ((9, 3), (2, 8)));
        }
    }

    #[test]
    fn plans_buildable_track_between_towns() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let mut sim = Sim::new(&w, 0);
        // The nearest open ground to each of the first two towns: a 5x5
        // square with nothing on it that track could cross.
        let clear = |t: Tile| {
            (0..5).all(|j| {
                (0..5).all(|i| {
                    let u = (t.0 + i - 2, t.1 + j - 2);
                    sim.tile_use(u).is_empty() && sim.track_tile_cost(&w, PLAYER, u).is_ok()
                })
            })
        };
        let near = |c: Tile| {
            (3..sim.size - 3)
                .flat_map(|z| (3..sim.size - 3).map(move |x| (x, z)))
                .filter(|&t| clear(t))
                .min_by_key(|t| t.0.abs_diff(c.0) + t.1.abs_diff(c.1))
                .unwrap()
        };
        let (a, b) = (near(sim.towns[0].center), near(sim.towns[1].center));
        let path = sim
            .plan_track(&w, PLAYER, a, b)
            .expect("a way between towns");
        assert_eq!((path[0], *path.last().unwrap()), (a, b));
        let first = Dir8::between(path[0], path[1]).unwrap();
        let cmd = Command::BuildTrack {
            path,
            kind: TrackKind::Heavy,
        };
        sim.apply(&w, PLAYER, &cmd).expect("the plan can be built");
        let g = super::super::graph::TrackGraph {
            rail: &sim.rail,
            scale: sim.scale,
            size: sim.size,
        };
        assert!(
            g.route((a, first), b).is_some(),
            "trains can run it end to end"
        );
    }
}
