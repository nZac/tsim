//! Town growth: towns grow every month, much faster when buses serve them.
//! Houses fill up, new ones go up beside the streets, and streets reach out
//! once the town runs out of room.

use super::Sim;
use super::news::NewsKind;
use super::rng::Rng;
use super::roads::{Dir, Owner, Tile, step};
use super::towns::{House, TownId};
use crate::world::World;

/// People per house at most: more near the centre, and more when served.
fn house_cap(centre: f32, served: bool) -> u16 {
    let base = 20.0 + 70.0 * centre * centre;
    (if served { base * 1.8 } else { base }) as u16
}

/// Population milestones that make the news.
const MILESTONES: [u32; 6] = [500, 1000, 2000, 5000, 10000, 20000];

impl Sim {
    /// Monthly growth for every town (after the month's figures roll over).
    pub(super) fn grow_towns(&mut self, world: &World) {
        let mut rng = Rng::new(self.rng.next_u64());
        for id in 0..self.towns.len() as TownId {
            let before = self.towns[id as usize].population;
            self.grow_town(world, id, &mut rng);
            self.recount_population();
            let after = self.towns[id as usize].population;
            if self.add_depots(world, id) > 0 {
                let t = &self.towns[id as usize];
                let text = format!("{} OPENS A NEW DEPOT", t.name);
                self.post(NewsKind::Town, text, None, Some(t.center));
            }
            if let Some(&m) = MILESTONES.iter().find(|&&m| before < m && after >= m) {
                let t = &self.towns[id as usize];
                let text = format!("{} PASSES {m} PEOPLE", t.name);
                self.post(NewsKind::Town, text, None, Some(t.center));
            }
        }
        // Houses filled up even where none were built: redraw them.
        self.changed();
    }

    fn grow_town(&mut self, world: &World, id: TownId, rng: &mut Rng) {
        let town = &self.towns[id as usize];
        let pop = town.population.max(1) as f32;
        // Share of the town that took a bus last month.
        let service = town.boarded_last_month as f32 / pop;
        // Food and goods in the depots help it grow too.
        let supplied = town.supplied_last_month as f32 / pop;
        let served = town.boarded_last_month > 0 || town.supplied_last_month > 0;
        // An unserved town adds a house or so a month at best; a well-served one
        // up to a dozen.
        let tries = if served {
            2 + (service * 40.0).min(10.0) as u32 + (supplied * 30.0).min(4.0) as u32
        } else {
            rng.chance(0.6) as u32
        };
        let (c, r) = (town.center, town.radius as i64 + 1);
        let mut built = 0;
        for _ in 0..tries {
            let mut grown = false;
            // A few random spots in reach; the first that can take more people.
            for _ in 0..12 {
                let dx = rng.below((2 * r + 1) as u32) as i64 - r;
                let dz = rng.below((2 * r + 1) as u32) as i64 - r;
                let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                let d = (dx as f32).hypot(dz as f32) / r as f32;
                if d > 1.0 || !world.contains(x, z) {
                    continue;
                }
                let t = (x as u32, z as u32);
                let cap = house_cap(1.0 - d, served);
                if let Some(i) = self.house_index(t) {
                    let h = &mut self.houses[i];
                    if h.town == id && h.population < cap {
                        h.population = (h.population + 2 + rng.below(6) as u16).min(cap);
                        grown = true;
                        break;
                    }
                } else if self.free_for_house(world, t) {
                    self.add_house(House {
                        tile: t,
                        town: id,
                        population: 3 + rng.below(6) as u16,
                        style: rng.below(256) as u8,
                    });
                    grown = true;
                    built += 1;
                    break;
                }
            }
            if !grown {
                // Full: push a street outward and widen the town.
                if self.extend_street(world, id, rng) {
                    let t = &mut self.towns[id as usize];
                    t.radius = (t.radius + 1).min(16);
                }
                break;
            }
        }
        if built > 0 {
            self.changed();
        }
    }

    fn house_index(&self, t: Tile) -> Option<usize> {
        let i = *self.house_grid.get(self.idx(t))?;
        (i > 0).then(|| i as usize - 1)
    }

    /// A dry, gentle, empty tile beside a road, without a stop next to it
    /// blocking anything (stops are on roads, so any free non-road tile works).
    fn free_for_house(&self, world: &World, t: Tile) -> bool {
        !self.roads.has(t)
            && self.house_at(t).is_none()
            && self.industry_at(t).is_none()
            && !world.tile_is_wet(t.0, t.1)
            && world.tile_slope(t.0, t.1) <= 2.0
            && self.beside_road(t)
    }

    /// Lengthens one of the town's dead-end streets by up to three tiles.
    fn extend_street(&mut self, world: &World, id: TownId, rng: &mut Rng) -> bool {
        let town = &self.towns[id as usize];
        let (c, r) = (town.center, town.radius as i64 + 1);
        // Dead ends of town streets near the edge of town.
        let mut ends: Vec<(Tile, Dir)> = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                if !world.contains(x, z) {
                    continue;
                }
                let t = (x as u32, z as u32);
                if self.roads.owner(t) != Some(Owner::Town) {
                    continue;
                }
                let links: Vec<Dir> = Dir::ALL
                    .into_iter()
                    .filter(|&d| self.roads.connects(t, d))
                    .collect();
                if let [only] = links[..] {
                    ends.push((t, only.opposite()));
                }
            }
        }
        if ends.is_empty() {
            return false;
        }
        let (mut at, dir) = ends[rng.below(ends.len() as u32) as usize];
        let mut laid = false;
        for _ in 0..3 {
            let Some(next) = step(at, dir, self.size) else {
                break;
            };
            if self.house_at(next).is_some()
                || self.industry_at(next).is_some()
                || world.tile_is_wet(next.0, next.1)
                || world.tile_slope(next.0, next.1) > super::economy::ROAD_MAX_SLOPE
            {
                break;
            }
            if !self.roads.has(next) {
                self.roads.place(next, Owner::Town);
            }
            self.roads.link(at, next);
            laid = true;
            at = next;
        }
        if laid {
            self.changed();
        }
        laid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn served_towns_grow_faster() {
        let w = World::flat(2, 9, 1);
        let mut a = Sim::new(&w, 0);
        let mut b = a.clone();
        let t = 0usize;
        let start = a.towns[t].population;
        for month in 0..24 {
            // Town 0 in `b` has a third of its people riding every month.
            b.towns[t].boarded_last_month = b.towns[t].population / 3;
            a.grow_towns(&w);
            b.grow_towns(&w);
            let _ = month;
        }
        let (pa, pb) = (a.towns[t].population, b.towns[t].population);
        assert!(pa >= start, "{pa} < {start}");
        assert!(pb > pa + 100, "served {pb} vs unserved {pa}");
    }
}
