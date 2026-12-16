//! Towns: a name, a centre, streets and houses full of people who want to travel.
//! They are laid out when a world is made, from its seed.

use super::Sim;
use super::command::Refusal;
use super::company::CompanyId;
use super::economy::{Money, OPINION_LOW, ROAD_MAX_SLOPE, demolish_opinion};
use super::rng::Rng;
use super::roads::{Dir, Owner, Tile, step};
use crate::world::World;
use serde::{Deserialize, Serialize};

pub type TownId = u16;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Town {
    pub id: TownId,
    pub name: String,
    pub center: Tile,
    /// How far the town reaches from its centre, in tiles (grows with the town).
    pub radius: u32,
    /// Sum of its houses' population (kept up to date by the sim).
    pub population: u32,
    /// Passengers who boarded at stops covering this town, this month and last.
    pub boarded_month: u32,
    pub boarded_last_month: u32,
    /// Tonnes of food and goods delivered to its depots, this month and last.
    #[serde(default)]
    pub supplied_month: u32,
    #[serde(default)]
    pub supplied_last_month: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct House {
    pub tile: Tile,
    pub town: TownId,
    pub population: u16,
    /// Picks colours and shape when drawn.
    pub style: u8,
}

/// How many towns a world gets, by its size step (S..2XL).
pub const TOWNS_BY_SIZE: [usize; 5] = [3, 7, 16, 32, 64];

const PREFIXES: [&str; 24] = [
    "ASH", "BROOK", "CLAY", "DUN", "ELM", "FAIR", "GLEN", "HIGH", "IRON", "KINGS", "LANG", "MILL",
    "NORTH", "OAK", "PINE", "RED", "STONE", "THORN", "WESTER", "WIL", "BRAM", "COLD", "HOLLOW",
    "SAND",
];
const SUFFIXES: [&str; 16] = [
    "FORD", "TON", "BURY", "FIELD", "WICK", "DALE", "MOUTH", "BY", "HAM", "STEAD", "WORTH",
    "BRIDGE", "PORT", "LEY", "COMBE", "HOLM",
];

fn town_name(rng: &mut Rng, taken: &[Town]) -> String {
    for _ in 0..50 {
        let name = format!(
            "{}{}",
            PREFIXES[rng.below(PREFIXES.len() as u32) as usize],
            SUFFIXES[rng.below(SUFFIXES.len() as u32) as usize]
        );
        if taken.iter().all(|t| t.name != name) {
            return name;
        }
    }
    format!("TOWN {}", taken.len() + 1)
}

/// Whether a tile is good for a street or a house.
fn buildable(world: &World, t: Tile, max_slope: f32) -> bool {
    !world.tile_is_wet(t.0, t.1) && world.tile_slope(t.0, t.1) <= max_slope
}

impl Sim {
    /// Lays out the world's towns. Deterministic for a given world.
    pub(super) fn generate_towns(&mut self, world: &World) {
        let mut rng = Rng::new(world.seed ^ 0x70E5_7E11);
        let want = TOWNS_BY_SIZE[world.size_step.min(TOWNS_BY_SIZE.len() - 1)];
        let size = world.size as i64;
        // Spread towns out: roughly an even share of the map each.
        let spacing = ((size * size) as f32 / want as f32).sqrt() * 0.55;
        let margin = 6i64.min(size / 8);
        let mut attempts = 0;
        while self.towns.len() < want && attempts < 4000 {
            attempts += 1;
            let x = margin + rng.below((size - 2 * margin) as u32) as i64;
            let z = margin + rng.below((size - 2 * margin) as u32) as i64;
            let c = (x as u32, z as u32);
            // A dry, gentle 5x5 patch for the centre.
            let ok = (-2..=2).all(|dz| {
                (-2..=2).all(|dx| {
                    let (tx, tz) = (x + dx, z + dz);
                    world.contains(tx, tz) && buildable(world, (tx as u32, tz as u32), 1.6)
                })
            });
            if !ok {
                continue;
            }
            let far = self.towns.iter().all(|t| {
                let d = (t.center.0 as f32 - x as f32).hypot(t.center.1 as f32 - z as f32);
                d >= spacing
            });
            if !far {
                continue;
            }
            // Mostly villages, some towns, the odd city.
            let radius = match rng.unit() {
                u if u < 0.15 => 7 + rng.below(3),
                u if u < 0.5 => 5 + rng.below(2),
                _ => 3 + rng.below(2),
            };
            let id = self.towns.len() as TownId;
            let name = town_name(&mut rng, &self.towns);
            self.towns.push(Town {
                id,
                name,
                center: c,
                radius,
                population: 0,
                boarded_month: 0,
                boarded_last_month: 0,
                supplied_month: 0,
                supplied_last_month: 0,
            });
            self.lay_streets(world, id, &mut rng);
            self.fill_houses(world, id, &mut rng);
        }
        self.recount_population();
    }

    /// A grid of streets: a main cross through the centre, then side streets every
    /// few tiles, shorter further out so the town is roughly round.
    fn lay_streets(&mut self, world: &World, id: TownId, rng: &mut Rng) {
        let town = &self.towns[id as usize];
        let (c, r) = (town.center, town.radius as i64);
        let block = 3 + rng.below(2) as i64;
        let mut lines: Vec<(Tile, Dir, i64)> = Vec::new();
        for k in -(r / block)..=(r / block) {
            let off = k * block;
            let reach = r - off.abs() / 2;
            // A north-south street at x = c.x + off and an east-west one at z = c.z + off.
            for (dx, dz, dir) in [(off, 0, Dir::N), (0, off, Dir::W)] {
                let (sx, sz) = (c.0 as i64 + dx, c.1 as i64 + dz);
                if world.contains(sx, sz) {
                    lines.push(((sx as u32, sz as u32), dir, reach));
                }
            }
        }
        for (start, dir, reach) in lines {
            // Walk out both ways from the line's middle until blocked.
            if !buildable(world, start, ROAD_MAX_SLOPE) {
                continue;
            }
            self.roads.place(start, Owner::Town);
            for d in [dir, dir.opposite()] {
                let mut at = start;
                for _ in 0..reach {
                    let Some(next) = step(at, d, world.size) else {
                        break;
                    };
                    if !buildable(world, next, ROAD_MAX_SLOPE) {
                        break;
                    }
                    self.roads.place(next, Owner::Town);
                    self.roads.link(at, next);
                    at = next;
                }
            }
        }
        // Join any town road tiles that touch so the grid is one network.
        let size = world.size;
        let (x0, z0) = (
            c.0.saturating_sub(r as u32 + 1),
            c.1.saturating_sub(r as u32 + 1),
        );
        for z in z0..(c.1 + r as u32 + 2).min(size) {
            for x in x0..(c.0 + r as u32 + 2).min(size) {
                if self.roads.owner((x, z)) != Some(Owner::Town) {
                    continue;
                }
                for d in [Dir::E, Dir::S] {
                    if let Some(n) = step((x, z), d, size)
                        && self.roads.owner(n) == Some(Owner::Town)
                    {
                        self.roads.link((x, z), n);
                    }
                }
            }
        }
    }

    /// Houses on free tiles beside the streets: denser and fuller near the centre.
    fn fill_houses(&mut self, world: &World, id: TownId, rng: &mut Rng) {
        let town = &self.towns[id as usize];
        let (c, r) = (town.center, town.radius as i64 + 1);
        let big = town.radius as f32 / 9.0;
        for dz in -r..=r {
            for dx in -r..=r {
                let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                if !world.contains(x, z) {
                    continue;
                }
                let t = (x as u32, z as u32);
                let d = (dx as f32).hypot(dz as f32) / r as f32;
                if d > 1.0 || self.roads.has(t) || self.house_at(t).is_some() {
                    continue;
                }
                if !buildable(world, t, 2.0) || !self.beside_road(t) {
                    continue;
                }
                if !rng.chance(0.92 - 0.45 * d) {
                    continue;
                }
                let centre = 1.0 - d;
                let pop = (6.0 + 60.0 * centre * centre * (0.5 + big)) * rng.range(0.6, 1.3);
                self.add_house(House {
                    tile: t,
                    town: id,
                    population: pop.round().max(3.0) as u16,
                    style: rng.below(256) as u8,
                });
            }
        }
    }

    /// Whether a tile has a road on one of its four sides.
    pub fn beside_road(&self, t: Tile) -> bool {
        Dir::ALL
            .into_iter()
            .filter_map(|d| step(t, d, self.size))
            .any(|n| self.roads.has(n))
    }

    pub(super) fn add_house(&mut self, h: House) {
        let i = self.idx(h.tile);
        self.house_grid[i] = self.houses.len() as u32 + 1;
        self.houses.push(h);
    }

    /// Knocks down the house on a tile; returns it.
    pub(super) fn remove_house(&mut self, t: Tile) -> Option<House> {
        let i = *self.house_grid.get(self.idx(t))?;
        if i == 0 {
            return None;
        }
        let h = self.houses.remove(i as usize - 1);
        self.rebuild_house_grid();
        self.recount_population();
        Some(h)
    }

    /// The house on a tile, if any.
    pub fn house_at(&self, t: Tile) -> Option<&House> {
        let i = *self.house_grid.get(self.idx(t))?;
        (i > 0).then(|| &self.houses[i as usize - 1])
    }

    /// Rebuilds lookups that are not saved (after loading).
    pub(super) fn rebuild_house_grid(&mut self) {
        self.house_grid = vec![0; (self.size * self.size) as usize];
        for (i, h) in self.houses.iter().enumerate() {
            let at = (h.tile.1 * self.size + h.tile.0) as usize;
            self.house_grid[at] = i as u32 + 1;
        }
    }

    pub(super) fn recount_population(&mut self) {
        for t in &mut self.towns {
            t.population = 0;
        }
        for h in &self.houses {
            self.towns[h.town as usize].population += h.population as u32;
        }
    }

    /// The town a tile belongs to: its house's town, or the nearest town whose
    /// reach covers it.
    pub fn town_at(&self, t: Tile) -> Option<TownId> {
        if let Some(h) = self.house_at(t) {
            return Some(h.town);
        }
        self.towns
            .iter()
            .map(|town| {
                let d =
                    (town.center.0 as f32 - t.0 as f32).hypot(town.center.1 as f32 - t.1 as f32);
                (town, d)
            })
            .filter(|(town, d)| *d <= town.radius as f32 + 1.5)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(town, _)| town.id)
    }

    /// `Command::DemolishHouse`: what knocking down the house on `t` costs.
    pub(super) fn quote_demolish(&self, t: Tile) -> Result<Money, Refusal> {
        match self.house_at(t) {
            Some(h) => Ok(self.demolish_cost(h.population)),
            None => Err(Refusal::at("NO HOUSE HERE", t)),
        }
    }

    /// Knocks the house down; its people leave and the public thinks less of
    /// the company (news if that turns them against it).
    pub(super) fn apply_demolish(&mut self, company: CompanyId, t: Tile) {
        let h = self.remove_house(t).expect("quoted");
        let c = self.company_mut(company);
        let before = c.opinion;
        c.opinion = c.opinion.saturating_sub(demolish_opinion(h.population));
        if before >= OPINION_LOW && c.opinion < OPINION_LOW {
            let text = format!(
                "{} RESIDENTS TURN AGAINST {}: FEWER WILL RIDE ITS BUSES",
                self.towns[h.town as usize].name,
                self.company(company).name
            );
            self.post(super::news::NewsKind::Warning, text, Some(company), Some(t));
        }
    }

    /// The town nearest a tile, and how far away its centre is.
    pub fn nearest_town(&self, t: Tile) -> Option<(TownId, f32)> {
        self.towns
            .iter()
            .map(|town| {
                let d =
                    (town.center.0 as f32 - t.0 as f32).hypot(town.center.1 as f32 - t.1 as f32);
                (town.id, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds_get_towns_with_streets_and_people() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let sim = Sim::new(&w, 0);
        assert!(sim.towns.len() >= 4, "got {}", sim.towns.len());
        for t in &sim.towns {
            assert!(t.population > 0, "{} is empty", t.name);
            assert!(sim.roads.has(t.center), "{} has a centre street", t.name);
            assert_eq!(sim.roads.owner(t.center), Some(Owner::Town));
            assert!(!w.tile_is_wet(t.center.0, t.center.1));
        }
        let names: std::collections::HashSet<_> = sim.towns.iter().map(|t| &t.name).collect();
        assert_eq!(names.len(), sim.towns.len(), "names are unique");
        for h in &sim.houses {
            assert!(!sim.roads.has(h.tile), "houses are off the road");
            assert!(sim.beside_road(h.tile));
            assert_eq!(sim.house_at(h.tile).unwrap().town, h.town);
        }
    }

    #[test]
    fn the_same_world_gets_the_same_towns() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let (a, b) = (Sim::new(&w, 0), Sim::new(&w, 0));
        let sig = |s: &Sim| {
            s.towns
                .iter()
                .map(|t| (t.name.clone(), t.center, t.population))
                .collect::<Vec<_>>()
        };
        assert_eq!(sig(&a), sig(&b));
    }

    #[test]
    fn flat_worlds_have_towns_too() {
        let w = World::flat(1, 9, 0);
        let sim = Sim::new(&w, 0);
        assert_eq!(sim.towns.len(), TOWNS_BY_SIZE[0]);
    }

    #[test]
    fn houses_block_roads() {
        let w = World::flat(1, 9, 0);
        let sim = Sim::new(&w, 0);
        let h = sim.houses[0].tile;
        let r = sim.road_tile_cost(&w, h).unwrap_err();
        assert_eq!(r.reason, "BUILDING IN THE WAY");
    }
}
