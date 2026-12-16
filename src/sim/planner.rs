//! Road planning: a cheap buildable route between two tiles over the terrain,
//! reusing existing roads where it can. Used by the rivals, AI agents and dev
//! tools; the player draws roads by hand.

use super::Sim;
use super::path::{Graph, astar, cap_for};
use super::roads::{Dir, Tile, step};
use crate::world::World;

/// Relative cost of a step onto a tile that already has road.
const REUSE: u32 = 2;
/// Relative cost of a step onto a tile that needs new road (plus slope).
const NEW: u32 = 6;

/// Open land as a search graph for a new road: steps onto existing road are
/// cheap, steps onto buildable land cost more (and more on slopes), and
/// anything unbuildable is not a node at all.
pub struct RoadPlanGraph<'a> {
    pub sim: &'a Sim,
    pub world: &'a World,
}

impl RoadPlanGraph<'_> {
    /// What stepping onto `t` costs, or `None` if no road can go there.
    fn cost(&self, t: Tile) -> Option<u32> {
        if self.sim.roads.has(t) {
            return Some(REUSE);
        }
        self.sim.road_tile_cost(self.world, t).ok()?;
        Some(NEW + (self.world.tile_slope(t.0, t.1) * 4.0) as u32)
    }
}

impl Graph for RoadPlanGraph<'_> {
    type Node = Tile;

    fn edges(&self, t: Tile, out: &mut Vec<(Tile, u32)>) {
        for d in Dir::ALL {
            if let Some(n) = step(t, d, self.sim.size)
                && let Some(c) = self.cost(n)
            {
                out.push((n, c));
            }
        }
    }

    /// Weighted: much faster, and the result is still a sensible road.
    fn estimate(&self, t: Tile, goal: Tile) -> u32 {
        (t.0.abs_diff(goal.0) + t.1.abs_diff(goal.1)) * REUSE * 2
    }
}

impl Sim {
    /// Tiles for a road from `from` to `to` (both included), avoiding water,
    /// buildings and cliffs and preferring existing roads, or `None`.
    pub fn plan_road(&self, world: &World, from: Tile, to: Tile) -> Option<Vec<Tile>> {
        let g = RoadPlanGraph { sim: self, world };
        g.cost(from)?;
        g.cost(to)?;
        astar(&g, from, to, cap_for(self.size, 300_000))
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
