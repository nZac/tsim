//! The track network as a directional search graph for trains.
//!
//! A node is `(tile, heading)`: a train at the tile's centre, travelling
//! `heading` (it came in on the link opposite). Its edges are the tile's
//! `exits` for that heading, each to the neighbour's centre with the same
//! heading as the link. A train can't reverse on open track, so `(t, E)` and
//! `(t, W)` are different nodes and a path never turns back on itself; that
//! is what keeps the search honest at switches. Costs are metres, plus a
//! little for each curve, so straighter routes win ties.

use super::{Dir8, RailState, step8};
use crate::sim::grid::Tile;
use crate::sim::path::{Graph, astar, cap_for};
use crate::world::Scale;

/// A train's place in the network: a tile and the way it is heading.
pub type TrackNode = (Tile, Dir8);

/// Extra cost of taking a curve rather than running straight, in metres.
const CURVE_M: u32 = 2;

/// The track network to search.
pub struct TrackGraph<'a> {
    pub rail: &'a RailState,
    pub scale: Scale,
    /// Tiles per side of the world.
    pub size: u32,
}

impl TrackGraph<'_> {
    /// What one link costs to run along, in whole metres.
    fn link_cost(&self, heading: Dir8, link: Dir8) -> u32 {
        let m = self.scale.metres(link.length()).round() as u32;
        m.max(1) + if link == heading { 0 } else { CURVE_M }
    }

    /// The cheapest way from `from` to any heading on tile `to`: the nodes in
    /// order, both ends included, or `None` if the track doesn't lead there.
    pub fn route(&self, from: TrackNode, to: Tile) -> Option<Vec<TrackNode>> {
        if from.0 == to {
            return Some(vec![from]);
        }
        let g = ToTile { g: self, goal: to };
        let path = astar(
            &g,
            (from.0, from.1 as u8),
            (to, ARRIVED),
            cap_for(self.size, 50_000),
        )?;
        // The goal node lost its heading: it is the last link taken.
        let mut nodes = vec![from];
        for w in path.windows(2) {
            let d = Dir8::between(w[0].0, w[1].0).expect("neighbours");
            nodes.push((w[1].0, d));
        }
        Some(nodes)
    }
}

impl Graph for TrackGraph<'_> {
    type Node = TrackNode;

    fn edges(&self, (t, heading): TrackNode, out: &mut Vec<(TrackNode, u32)>) {
        for l in self.rail.exits(t, heading) {
            if let Some(n) = step8(t, l, self.size) {
                out.push(((n, l), self.link_cost(heading, l)));
            }
        }
    }

    /// Octile distance in metres: never more than the real cost.
    fn estimate(&self, (t, _): TrackNode, (goal, _): TrackNode) -> u32 {
        octile_m(self.scale, t, goal)
    }
}

/// Octile distance between two tiles (diagonal steps allowed), in metres.
pub(super) fn octile_m(scale: Scale, a: Tile, b: Tile) -> u32 {
    let (dx, dz) = (a.0.abs_diff(b.0), a.1.abs_diff(b.1));
    let (lo, hi) = (dx.min(dz) as f32, dx.max(dz) as f32);
    scale
        .metres(lo * std::f32::consts::SQRT_2 + (hi - lo))
        .floor() as u32
}

/// Heading value for "arrived at the goal tile, any heading".
const ARRIVED: u8 = 8;

/// `TrackGraph` with every arrival at one tile folded into a single goal node.
struct ToTile<'a, 'b> {
    g: &'a TrackGraph<'b>,
    goal: Tile,
}

impl Graph for ToTile<'_, '_> {
    type Node = (Tile, u8);

    fn edges(&self, (t, h): (Tile, u8), out: &mut Vec<((Tile, u8), u32)>) {
        if h == ARRIVED {
            return;
        }
        let heading = Dir8::ALL[h as usize];
        for l in self.g.rail.exits(t, heading) {
            if let Some(n) = step8(t, l, self.g.size) {
                let h = if n == self.goal { ARRIVED } else { l as u8 };
                out.push(((n, h), self.g.link_cost(heading, l)));
            }
        }
    }

    fn estimate(&self, (t, _): (Tile, u8), (goal, _): (Tile, u8)) -> u32 {
        octile_m(self.g.scale, t, goal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Sim;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::rail::TrackKind;
    use crate::world::World;

    fn track(s: &mut Sim, w: &World, path: Vec<Tile>) {
        let cmd = Command::BuildTrack {
            path,
            kind: TrackKind::Heavy,
        };
        s.apply(w, PLAYER, &cmd).unwrap();
    }

    #[test]
    fn trains_follow_links_and_never_reverse() {
        let w = World::flat(1, 5, 0);
        let mut s = Sim::new(&w, 0);
        s.houses.clear();
        s.after_load();
        // A main line west to east with a branch curving off north-east at x=12.
        track(&mut s, &w, (10..=20).map(|x| (x, 30)).collect());
        track(
            &mut s,
            &w,
            vec![(11, 30), (12, 30), (13, 29), (14, 28), (15, 28)],
        );
        let g = TrackGraph {
            rail: &s.rail,
            scale: s.scale,
            size: s.size,
        };
        let p = g
            .route(((10, 30), Dir8::E), (15, 28))
            .expect("via the switch");
        assert_eq!(p.first(), Some(&((10, 30), Dir8::E)));
        assert_eq!(p.last(), Some(&((15, 28), Dir8::E)));
        assert!(p.contains(&((13, 29), Dir8::NE)));
        // Heading west at the far end, the branch is behind: no way there.
        assert!(g.route(((20, 30), Dir8::W), (15, 28)).is_none());
        // The main line goes through.
        let main = g.route(((10, 30), Dir8::E), (20, 30)).unwrap();
        assert_eq!(main.len(), 11);
        // From the branch the train can only head back to the main line
        // westwards: the switch doesn't lead east.
        assert!(g.route(((15, 28), Dir8::W), (20, 30)).is_none());
        assert!(g.route(((15, 28), Dir8::W), (10, 30)).is_some());
        // Searching with astar directly between nodes works too.
        let n = astar(&g, ((10, 30), Dir8::E), ((20, 30), Dir8::E), 1000).unwrap();
        assert_eq!(n.len(), 11);
    }
}
