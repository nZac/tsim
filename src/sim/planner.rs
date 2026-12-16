//! Road planning: a cheap buildable route between two tiles over the terrain,
//! reusing existing roads where it can. Used by the rivals, AI agents and dev
//! tools; the player draws roads by hand.

use super::Sim;
use super::roads::{Dir, Tile, step};
use crate::world::World;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// Relative cost of a step onto a tile that already has road.
const REUSE: u32 = 2;
/// Relative cost of a step onto a tile that needs new road (plus slope).
const NEW: u32 = 6;

impl Sim {
    /// Tiles for a road from `from` to `to` (both included), avoiding water,
    /// buildings and cliffs and preferring existing roads, or `None`.
    pub fn plan_road(&self, world: &World, from: Tile, to: Tile) -> Option<Vec<Tile>> {
        let cost_of = |t: Tile| -> Option<u32> {
            if self.roads.has(t) {
                return Some(REUSE);
            }
            self.road_tile_cost(world, t).ok()?;
            Some(NEW + (world.tile_slope(t.0, t.1) * 4.0) as u32)
        };
        cost_of(from)?;
        cost_of(to)?;
        // Weighted heuristic: much faster, and the result is still a sensible road.
        let h = |t: Tile| (t.0.abs_diff(to.0) + t.1.abs_diff(to.1)) * REUSE * 2;
        let mut open = BinaryHeap::new();
        let mut came: HashMap<Tile, Tile> = HashMap::new();
        let mut best: HashMap<Tile, u32> = HashMap::new();
        best.insert(from, 0);
        open.push(Reverse((h(from), 0u32, from)));
        let mut expanded = 0u32;
        while let Some(Reverse((_, g, t))) = open.pop() {
            if t == to {
                let mut path = vec![t];
                let mut at = t;
                while let Some(&p) = came.get(&at) {
                    path.push(p);
                    at = p;
                }
                path.reverse();
                return Some(path);
            }
            if best.get(&t).is_some_and(|&b| b < g) {
                continue;
            }
            expanded += 1;
            if expanded > 300_000 {
                return None;
            }
            for d in Dir::ALL {
                let Some(n) = step(t, d, self.size) else {
                    continue;
                };
                let Some(c) = cost_of(n) else { continue };
                let ng = g + c;
                if best.get(&n).is_none_or(|&b| ng < b) {
                    best.insert(n, ng);
                    came.insert(n, t);
                    open.push(Reverse((ng + h(n), ng, n)));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;

    #[test]
    fn plans_a_buildable_road_between_towns() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let mut sim = Sim::new(&w, 0);
        let (a, b) = (sim.towns[0].center, sim.towns[1].center);
        let path = sim
            .plan_road(&w, a, b)
            .expect("a way between the first two towns");
        assert_eq!((path[0], *path.last().unwrap()), (a, b));
        let cmd = Command::BuildRoad { path };
        sim.apply(&w, 0, &cmd).expect("the plan can be built");
        assert!(crate::sim::vehicles::find_path(&sim, a, b).is_some());
    }
}
