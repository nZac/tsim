//! The layer registry: every static model the renderer draws, in one list.
//!
//! A layer is one GPU buffer, rebuilt only when its version changes. To draw a
//! new kind of thing (rail track, city buildings), write its model in
//! `models/<name>.rs` with a `fn(&World, &Sim, &mut MeshBuf)` that appends every
//! instance, and add a `Layer` here. `gpu.rs` needs no change.
//!
//! Within a pass, layers draw in list order.

use crate::render::models::{self, MeshBuf};
use crate::sim::Sim;
use crate::world::World;

/// How a layer is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Flat on the ground (roads, yards, markings): pulled towards the camera
    /// in depth so it wins against the terrain, and casts no shadow.
    Decal,
    /// Standing geometry (buildings): lit, and casts shadows.
    Solid,
}

pub struct Layer {
    /// Names the layer's GPU buffers (shows in GPU debuggers).
    pub name: &'static str,
    pub pass: Pass,
    /// Changes whenever the layer's content may have changed. Values must be
    /// unique across sims (like `Sim::version`), so loading another game
    /// always rebuilds.
    pub version: fn(&Sim) -> u64,
    /// Appends the layer's geometry.
    pub build: fn(&World, &Sim, &mut MeshBuf),
}

/// Per-layer versions (`Sim::versions`): each layer rebuilds only when what it
/// draws changes.
fn roads(sim: &Sim) -> u64 {
    sim.versions.roads
}

fn buildings(sim: &Sim) -> u64 {
    sim.versions.buildings
}

/// Construction clips the open surfaces around an industry.
fn industry_yards(sim: &Sim) -> u64 {
    buildings(sim).max(rail(sim)).max(stops(sim))
}

/// Town buildings face their street, so road edits can turn them too.
fn town_buildings(sim: &Sim) -> u64 {
    sim.versions.buildings.max(sim.versions.roads)
}

/// Track is drawn differently where it crosses a road.
fn rail(sim: &Sim) -> u64 {
    sim.versions.rail.max(sim.versions.roads)
}

/// Stops face along their road, so road edits can turn them too.
fn stops(sim: &Sim) -> u64 {
    sim.versions.stations.max(sim.versions.roads)
}

pub static LAYERS: &[Layer] = &[
    Layer {
        name: "industry yards",
        pass: Pass::Decal,
        version: industry_yards,
        build: models::industry::yards,
    },
    Layer {
        name: "roads",
        pass: Pass::Decal,
        version: roads,
        build: models::road::build,
    },
    Layer {
        name: "track beds",
        pass: Pass::Decal,
        version: rail,
        build: models::rail::beds,
    },
    Layer {
        name: "stop bays",
        pass: Pass::Decal,
        version: stops,
        build: models::stop::bays,
    },
    Layer {
        name: "houses",
        pass: Pass::Solid,
        version: town_buildings,
        build: models::house::build,
    },
    Layer {
        name: "shops",
        pass: Pass::Solid,
        version: town_buildings,
        build: models::shop::build,
    },
    Layer {
        name: "offices",
        pass: Pass::Solid,
        version: town_buildings,
        build: models::office::build,
    },
    Layer {
        name: "works",
        pass: Pass::Solid,
        version: town_buildings,
        build: models::works::build,
    },
    Layer {
        name: "industry buildings",
        pass: Pass::Solid,
        version: buildings,
        build: models::industry::build,
    },
    Layer {
        name: "track",
        pass: Pass::Solid,
        version: rail,
        build: models::rail::build,
    },
    Layer {
        name: "monorail",
        pass: Pass::Solid,
        version: rail,
        build: models::monorail::build,
    },
    Layer {
        name: "platforms",
        pass: Pass::Solid,
        version: stops,
        build: models::platform::build,
    },
    Layer {
        name: "stops",
        pass: Pass::Solid,
        version: stops,
        build: models::stop::shelters,
    },
];

/// Builds one layer's mesh.
pub fn build(layer: &Layer, world: &World, sim: &Sim) -> MeshBuf {
    let mut buf = MeshBuf::default();
    (layer.build)(world, sim, &mut buf);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::roads::l_path;

    #[test]
    fn every_layer_builds_valid_meshes() {
        let w = World::generate_with_id(1, 7, 0, 0);
        let mut sim = Sim::new(&w, 0);
        let path = l_path((10, 10), (14, 10));
        sim.apply(&w, 0, &Command::BuildRoad { path }).unwrap();
        let _ = sim.apply(&w, 0, &Command::BuildStation { tile: (12, 10) });
        let track = (20..26).map(|x| (x, 12)).collect();
        let _ = sim.apply(
            &w,
            0,
            &Command::BuildTrack {
                path: track,
                kind: Default::default(),
            },
        );
        let _ = sim.apply(
            &w,
            0,
            &Command::BuildTrack {
                path: (20..26).map(|x| (x, 16)).collect(),
                kind: crate::sim::rail::TrackKind::Monorail,
            },
        );
        for layer in LAYERS {
            let m = build(layer, &w, &sim);
            assert_eq!(m.indices.len() % 3, 0, "{}", layer.name);
            assert!(
                m.indices.iter().all(|&i| (i as usize) < m.vertices.len()),
                "{}",
                layer.name
            );
        }
        let names: Vec<_> = LAYERS.iter().map(|l| l.name).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(names.len(), unique.len(), "layer names are unique");
    }
}
