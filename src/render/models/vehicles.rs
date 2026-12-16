//! Every vehicle, rebuilt each frame at its position between the last tick and
//! the next. One model per `VehicleKind`: a new kind (a train's consist) adds
//! a model file and one arm in `build`.

use super::{MeshBuf, bus, oriented_box, train, truck};
use crate::render::units;
use crate::sim::Sim;
use crate::sim::vehicles::{Vehicle, VehicleId, VehicleKind};
use crate::world::{Scale, World};

/// Where one vehicle is drawn this frame.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// Ground position (X, Z in tiles).
    pub pos: [f32; 2],
    /// Direction of travel, radians (atan2 of z and x).
    pub heading: f32,
    /// Height of the underside of the wheels (just above the terrain).
    pub ground: f32,
    /// Its company's colour.
    pub color: u32,
    pub scale: Scale,
}

impl Pose {
    /// `metres` in render units.
    pub fn m(&self, metres: f32) -> f32 {
        units::m(self.scale, metres)
    }

    /// A point `metres` ahead of the centre along the heading (negative is behind).
    pub fn ahead(&self, metres: f32) -> [f32; 2] {
        let l = self.m(metres);
        [
            self.pos[0] + self.heading.cos() * l,
            self.pos[1] + self.heading.sin() * l,
        ]
    }
}

/// Wheels sit this far above the terrain, so they don't sink into it on slopes.
const CLEARANCE: f32 = 0.36;

/// Every vehicle at `alpha` (0..1) of the way through the current tick, with a
/// marker over `selected`.
pub fn build(world: &World, sim: &Sim, alpha: f32, selected: Option<VehicleId>) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let scale = world.scale();
    super::signal::draw(&mut buf, world, sim);
    for v in &sim.vehicles {
        if v.train.is_some() {
            if let Some(front) = train::draw(&mut buf, world, sim, v, alpha)
                && selected == Some(v.id)
            {
                marker(&mut buf, &front);
            }
            continue;
        }
        let (pos, heading) = Sim::vehicle_pose(v, alpha);
        let pose = Pose {
            pos,
            heading,
            ground: world.mesh_height(pos[0], pos[1]) + units::m(scale, CLEARANCE),
            color: sim.company(v.owner).color,
            scale,
        };
        model(v.kind())(&mut buf, v, &pose);
        if selected == Some(v.id) {
            marker(&mut buf, &pose);
        }
    }
    buf
}

/// The model that draws a kind of vehicle.
fn model(kind: VehicleKind) -> fn(&mut MeshBuf, &Vehicle, &Pose) {
    match kind {
        VehicleKind::Bus => bus::model,
        VehicleKind::Truck => truck::model,
        VehicleKind::Train | VehicleKind::Tram => train::model,
    }
}

/// A small gold block floating over the selected vehicle.
fn marker(buf: &mut MeshBuf, p: &Pose) {
    let (h, g) = (p.m(0.6), p.ground);
    oriented_box(
        buf,
        p.pos,
        p.heading,
        h,
        h,
        g + p.m(4.8),
        g + p.m(6.0),
        0xFFD24A,
        0xFFD24A,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::roads::l_path;
    use crate::sim::routes::RouteSpec;

    #[test]
    fn vehicles_stand_on_the_ground_and_the_selected_one_is_marked() {
        let w = World::flat(1, 77, 1);
        let mut sim = Sim::new(&w, 0);
        let path = l_path((10, 10), (20, 10));
        sim.apply(&w, 0, &Command::BuildRoad { path }).unwrap();
        let a = sim.apply(&w, 0, &Command::BuildStation { tile: (11, 10) });
        let b = sim.apply(&w, 0, &Command::BuildStation { tile: (19, 10) });
        assert!(a.is_ok() && b.is_ok());
        let stops = sim.stations.iter().map(|s| s.id).collect();
        sim.apply(
            &w,
            0,
            &Command::BuyBus {
                route: RouteSpec::Stops(stops),
            },
        )
        .unwrap();
        let id = sim.vehicles[0].id;
        let plain = build(&w, &sim, 0.5, None);
        assert!(!plain.vertices.is_empty());
        let ground = w.mesh_height(11.5, 10.5);
        assert!(plain.vertices.iter().all(|v| v.pos[1] >= ground));
        let marked = build(&w, &sim, 0.5, Some(id));
        assert!(marked.vertices.len() > plain.vertices.len());
    }
}
