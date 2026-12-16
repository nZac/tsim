//! What is on a tile: the one place that answers "can I build here?".
//!
//! Layers are not exclusive. A tile can hold road and a stop now, and road and
//! tram track later, so this is a struct of layers rather than an enum. A new
//! layer (zones) adds a field here and its builders and towns then
//! see it through `Sim::tile_use`.

use super::Sim;
use super::rail::TrackKind;
use super::roads::Tile;
use super::stations::StationId;
use crate::world::World;

/// The layers on one tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileUse {
    pub road: bool,
    /// Index into `Sim::houses`.
    pub house: Option<usize>,
    /// Index into `Sim::industries`.
    pub industry: Option<usize>,
    pub station: Option<StationId>,
    /// Track and its kind. Heavy rail shares a tile with road only at a
    /// level crossing; tram track will share any road tile.
    pub rail: Option<TrackKind>,
    /// A rail station's platform stands on this tile (its track is locked).
    pub rail_station: Option<StationId>,
}

impl TileUse {
    /// A house or an industry stands here.
    pub fn building(&self) -> bool {
        self.house.is_some() || self.industry.is_some()
    }

    /// Nothing at all is here.
    pub fn is_empty(&self) -> bool {
        *self == TileUse::default()
    }
}

impl Sim {
    /// Everything on tile `t`.
    pub fn tile_use(&self, t: Tile) -> TileUse {
        let road = self.roads.has(t);
        let grid = |g: &[u32]| match g.get(self.idx(t)) {
            Some(&i) if i > 0 => Some(i as usize - 1),
            _ => None,
        };
        TileUse {
            road,
            house: grid(&self.house_grid),
            industry: grid(&self.industry_grid),
            // Stops stand only on roads, so only road tiles need the search.
            station: road.then(|| self.station_at(t).map(|s| s.id)).flatten(),
            rail: self.rail.get(t).map(|k| k.kind),
            rail_station: self
                .rail
                .has(t)
                .then(|| self.rail_station_at(t).map(|s| s.id))
                .flatten(),
        }
    }

    /// Dry land no steeper than `max_slope` with no building or track on it.
    pub fn site_free(&self, world: &World, t: Tile, max_slope: f32) -> bool {
        let here = self.tile_use(t);
        !world.tile_is_wet(t.0, t.1)
            && world.tile_slope(t.0, t.1) <= max_slope
            && !here.building()
            && here.rail.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;
    use crate::sim::roads::l_path;

    #[test]
    fn layers_are_reported_together() {
        let w = World::flat(1, 9, 0);
        let mut s = Sim::new(&w, 0);
        let h = s.houses[0].tile;
        let u = s.tile_use(h);
        assert!(u.building() && !u.road && u.house == Some(0));
        let open = (0..s.size)
            .flat_map(|z| (0..s.size).map(move |x| (x, z)))
            .find(|&t| s.tile_use(t).is_empty() && s.tile_use((t.0 + 1, t.1)).is_empty())
            .unwrap();
        s.apply(
            &w,
            PLAYER,
            &Command::BuildRoad {
                path: l_path(open, (open.0 + 1, open.1)),
            },
        )
        .unwrap();
        s.apply(&w, PLAYER, &Command::BuildStation { tile: open })
            .unwrap();
        let u = s.tile_use(open);
        assert!(u.road && u.station.is_some() && !u.building());
        assert!(!s.site_free(&w, h, 9.0));
    }
}
