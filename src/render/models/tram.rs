//! Tram track: rails inlaid in the road. A strip of paler paving (setts) down
//! the middle of the roadway with two flush steel rails in it, draped on the
//! road surface above its kerbs and centre line. Pieces follow the street, so
//! unlike heavy rail they include 90 degree corners. The track is a real
//! object, so its sizes are metres (`units::m`).

use super::MeshBuf;
use super::rail::{Spine, link_spine, piece_spine, ribbon, sleepers_and_rails};
use crate::render::units::m;
use crate::sim::Sim;
use crate::sim::grid::Tile;
use crate::sim::rail::{Dir8, TrackKind, loose_links_of, pieces_of};
use crate::world::{Scale, World};
use std::collections::BTreeMap;

const SETTS: u32 = 0x8A867C;
/// Half the width of the paved strip, in metres (the gauge plus a margin).
const STRIP_HALF_M: f32 = 1.25;
/// Lifts above the ground, in tiles: over the road's asphalt (0.02) and
/// centre-line paint (0.03).
const STRIP_LIFT: f32 = 0.034;
const RAIL_LIFT: f32 = 0.036;

/// One tile of tram track. `bed` draws the paving strip (decal pass),
/// otherwise the rails (solid pass).
pub fn tile(buf: &mut MeshBuf, world: &World, scale: Scale, t: Tile, links: u8, bed: bool) {
    let mut spines: Vec<Spine> = pieces_of(TrackKind::Tram, links)
        .map(|(a, b)| piece_spine(t, a, b))
        .collect();
    // A track that ends: a stub to the centre.
    spines.extend(loose_links_of(TrackKind::Tram, links).map(|d| link_spine(t, d, 0.0, 1.0)));
    for s in &spines {
        if bed {
            ribbon(buf, world, s, m(scale, STRIP_HALF_M), STRIP_LIFT, SETTS);
        } else {
            sleepers_and_rails(buf, world, scale, s, RAIL_LIFT, false);
        }
    }
}

/// The build preview for tram track along `path`: each tile with the links it
/// would have once built, drawn whole.
pub fn ghost(world: &World, sim: &Sim, path: &[Tile]) -> MeshBuf {
    let mut links: BTreeMap<Tile, u8> = BTreeMap::new();
    for w in path.windows(2) {
        if let Some(d) = Dir8::between(w[0], w[1]) {
            *links.entry(w[0]).or_insert(sim.rail.links(w[0])) |= d.bit();
            *links.entry(w[1]).or_insert(sim.rail.links(w[1])) |= d.opposite().bit();
        }
    }
    let mut buf = MeshBuf::default();
    for (&t, &l) in &links {
        tile(&mut buf, world, world.scale(), t, l, true);
        tile(&mut buf, world, world.scale(), t, l, false);
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::grid::l_path;

    #[test]
    fn tram_rails_lie_on_the_road_not_under_it() {
        let w = World::flat(1, 77, 1);
        let mut sim = Sim::new(&w, 0);
        sim.company_mut(PLAYER).money = 10_000_000;
        let path: Vec<Tile> = (20..=30)
            .map(|x| (x, 60))
            .chain((61..=70).map(|z| (30, z)))
            .collect();
        sim.apply(&w, PLAYER, &Command::BuildRoad { path: path.clone() })
            .unwrap();
        sim.apply(
            &w,
            PLAYER,
            &Command::BuildTrack {
                path: path.clone(),
                kind: TrackKind::Tram,
            },
        )
        .unwrap();
        let mut bed = MeshBuf::default();
        let mut rails = MeshBuf::default();
        for (t, k) in sim.rail.tiles() {
            tile(&mut bed, &w, w.scale(), t, k.links, true);
            tile(&mut rails, &w, w.scale(), t, k.links, false);
        }
        assert!(!bed.vertices.is_empty() && !rails.vertices.is_empty());
        let ground = w.mesh_height(25.5, 60.5);
        assert!(
            bed.vertices
                .iter()
                .all(|v| v.pos[1] >= ground + STRIP_LIFT - 1e-4)
        );
        assert!(
            rails
                .vertices
                .iter()
                .all(|v| v.pos[1] >= ground + RAIL_LIFT - 1e-4)
        );
        // The ghost draws the same track for a path.
        let g = ghost(&w, &sim, &l_path((20, 60), (24, 60)));
        assert!(!g.vertices.is_empty());
    }
}
