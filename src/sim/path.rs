//! Shortest paths over any network on the grid. A network says how its search
//! nodes link up (`Graph`); `astar` finds the cheapest way between two nodes.
//! Roads search over tiles; rail will search over (tile, direction).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::Hash;

/// A network to search: nodes, the steps out of each with their costs, and a
/// guess of the cost left to the goal.
pub trait Graph {
    type Node: Copy + Eq + Hash + Ord;

    /// The nodes one step from `n`, with what each step costs. Appends to `out`.
    fn edges(&self, n: Self::Node, out: &mut Vec<(Self::Node, u32)>);

    /// A guess at the cost from `n` to `goal`. Never over the true cost for a
    /// shortest path; over it trades the shortest path for a faster search.
    fn estimate(&self, n: Self::Node, goal: Self::Node) -> u32;
}

/// The cheapest path from `from` to `to`, both included, or `None` if there is
/// none or the search expands more than `max_expanded` nodes.
///
/// Deterministic: ties in the open list break on (cost so far, node), and the
/// hash maps are only looked up, never iterated.
pub fn astar<G: Graph>(
    g: &G,
    from: G::Node,
    to: G::Node,
    max_expanded: u32,
) -> Option<Vec<G::Node>> {
    astar_bounded(g, from, to, max_expanded).ok().flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SearchLimit;

/// Like `astar`, with a separate result for a search that ran out of work.
pub(crate) fn astar_bounded<G: Graph>(
    g: &G,
    from: G::Node,
    to: G::Node,
    max_expanded: u32,
) -> Result<Option<Vec<G::Node>>, SearchLimit> {
    if from == to {
        return Ok(Some(vec![from]));
    }
    let mut open = BinaryHeap::new();
    let mut came: HashMap<G::Node, G::Node> = HashMap::new();
    let mut best: HashMap<G::Node, u32> = HashMap::new();
    let mut edges = Vec::new();
    best.insert(from, 0);
    open.push(Reverse((g.estimate(from, to), 0u32, from)));
    let mut expanded = 0u32;
    while let Some(Reverse((_, cost, n))) = open.pop() {
        if n == to {
            let mut path = vec![n];
            let mut at = n;
            while let Some(&p) = came.get(&at) {
                path.push(p);
                at = p;
            }
            path.reverse();
            return Ok(Some(path));
        }
        if best.get(&n).is_some_and(|&b| b < cost) {
            continue;
        }
        expanded += 1;
        if expanded > max_expanded {
            return Err(SearchLimit);
        }
        edges.clear();
        g.edges(n, &mut edges);
        for &(m, step) in &edges {
            let c = cost + step;
            if best.get(&m).is_none_or(|&b| c < b) {
                best.insert(m, c);
                came.insert(m, n);
                open.push(Reverse((c + g.estimate(m, to), c, m)));
            }
        }
    }
    Ok(None)
}

/// An expansion cap for a search on a world of `size` tiles per side: at least
/// `floor`, and enough to visit every tile once on big worlds.
pub fn cap_for(size: u32, floor: u32) -> u32 {
    size.saturating_mul(size).max(floor)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of nodes 0..n where each links to the next and the one after
    /// (the long hop costing more than two short ones).
    struct Line(u32);

    impl Graph for Line {
        type Node = u32;
        fn edges(&self, n: u32, out: &mut Vec<(u32, u32)>) {
            if n + 1 < self.0 {
                out.push((n + 1, 1));
            }
            if n + 2 < self.0 {
                out.push((n + 2, 3));
            }
        }
        fn estimate(&self, n: u32, goal: u32) -> u32 {
            goal.abs_diff(n)
        }
    }

    #[test]
    fn finds_the_cheapest_way_and_respects_the_cap() {
        let g = Line(10);
        assert_eq!(astar(&g, 0, 4, 100), Some(vec![0, 1, 2, 3, 4]));
        assert_eq!(astar(&g, 3, 3, 100), Some(vec![3]));
        assert_eq!(astar(&g, 4, 0, 100), None, "edges only go up");
        assert_eq!(astar_bounded(&g, 0, 9, 3), Err(SearchLimit));
        assert_eq!(astar_bounded(&g, 9, 0, 100), Ok(None));
    }
}
