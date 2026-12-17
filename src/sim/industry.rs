//! Industry: farms and mines produce raw cargo; smelters and factories turn
//! what is delivered to them into something worth more; depots in towns take
//! food and goods. Trucks carry it all between truck stops.
//!
//! The chains: farm -> food -> depot; mine -> ore -> smelter -> steel ->
//! factory -> goods -> depot.

use super::Sim;
use super::rng::Rng;
use super::roads::Tile;
use super::towns::TownId;
use crate::world::{Scale, World};
use serde::{Deserialize, Serialize};

pub type IndustryId = u32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cargo {
    Food,
    Ore,
    Steel,
    Goods,
}

impl Cargo {
    pub const COUNT: usize = 4;
    pub const ALL: [Cargo; Cargo::COUNT] = [Cargo::Food, Cargo::Ore, Cargo::Steel, Cargo::Goods];

    pub fn name(self) -> &'static str {
        match self {
            Cargo::Food => "FOOD",
            Cargo::Ore => "ORE",
            Cargo::Steel => "STEEL",
            Cargo::Goods => "GOODS",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// The colour of its load on a truck.
    pub fn color(self) -> u32 {
        match self {
            Cargo::Food => 0xD9B44A,
            Cargo::Ore => 0x6E5A4A,
            Cargo::Steel => 0x9AA7B4,
            Cargo::Goods => 0x5A8FD0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndustryKind {
    Farm,
    Mine,
    Smelter,
    Factory,
    Depot,
}

impl IndustryKind {
    pub fn name(self) -> &'static str {
        match self {
            IndustryKind::Farm => "FARM",
            IndustryKind::Mine => "MINE",
            IndustryKind::Smelter => "SMELTER",
            IndustryKind::Factory => "FACTORY",
            IndustryKind::Depot => "DEPOT",
        }
    }

    pub fn produces(self) -> Option<Cargo> {
        match self {
            IndustryKind::Farm => Some(Cargo::Food),
            IndustryKind::Mine => Some(Cargo::Ore),
            IndustryKind::Smelter => Some(Cargo::Steel),
            IndustryKind::Factory => Some(Cargo::Goods),
            IndustryKind::Depot => None,
        }
    }

    pub fn accepts(self) -> &'static [Cargo] {
        match self {
            IndustryKind::Farm | IndustryKind::Mine => &[],
            IndustryKind::Smelter => &[Cargo::Ore],
            IndustryKind::Factory => &[Cargo::Steel],
            IndustryKind::Depot => &[Cargo::Food, Cargo::Goods],
        }
    }

    /// Tiles along each side of its square footprint on the legacy 12 m grid.
    pub fn size(self) -> u32 {
        match self {
            IndustryKind::Mine => 2,
            IndustryKind::Depot => 1,
            _ => 3,
        }
    }

    /// Tiles along each side of its footprint at `scale`. Farms, mines and
    /// works keep their size in metres (36 m, a mine 24 m); a depot takes one
    /// town plot, like a house.
    pub fn size_at(self, scale: Scale) -> u32 {
        match self {
            IndustryKind::Depot => 1,
            _ => (scale
                .tiles(self.size() as f32 * Scale::LEGACY.metres_per_tile)
                .round() as u32)
                .max(1),
        }
    }

    /// Tonnes a day a farm or mine produces (secondary industries make what
    /// they are given).
    fn daily_output(self) -> f32 {
        match self {
            IndustryKind::Farm => 6.0,
            IndustryKind::Mine => 8.0,
            _ => 0.0,
        }
    }

    /// One letter for the agents' ASCII map.
    pub fn letter(self) -> char {
        match self {
            IndustryKind::Farm => 'F',
            IndustryKind::Mine => 'M',
            IndustryKind::Smelter => 'X',
            IndustryKind::Factory => 'K',
            IndustryKind::Depot => 'D',
        }
    }
}

/// Tonnes of delivered input a smelter or factory can turn into output a day.
pub const PROCESS_PER_DAY: u32 = 12;
/// People in a town per depot (it has at least one).
pub const PEOPLE_PER_DEPOT: u32 = 800;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Industry {
    pub id: IndustryId,
    pub kind: IndustryKind,
    /// The footprint's north-west tile.
    pub tile: Tile,
    pub name: String,
    pub town: Option<TownId>,
    /// Delivered input waiting to be processed.
    #[serde(default)]
    pub stock: u32,
    /// Tonnes produced, carried away (picked up from its stops) and received
    /// (delivered to it), this month and last.
    #[serde(default)]
    pub produced_month: u32,
    #[serde(default)]
    pub produced_last_month: u32,
    #[serde(default)]
    pub transported_month: u32,
    #[serde(default)]
    pub transported_last_month: u32,
    #[serde(default)]
    pub received_month: u32,
    #[serde(default)]
    pub received_last_month: u32,
    /// Fractions of a tonne produced but not yet whole.
    #[serde(default)]
    pub carry: f32,
    /// Tiles along each side (`IndustryKind::size_at` the world's scale);
    /// 0 in saves from before the finer grid, which means `kind.size()`.
    #[serde(default)]
    pub side: u32,
}

impl Industry {
    /// Tiles along each side of its square footprint.
    pub fn size(&self) -> u32 {
        if self.side == 0 {
            self.kind.size()
        } else {
            self.side
        }
    }

    pub fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        let n = self.size();
        (0..n).flat_map(move |dz| (0..n).map(move |dx| (self.tile.0 + dx, self.tile.1 + dz)))
    }

    /// The middle of the footprint, in world units.
    pub fn center(&self) -> [f32; 2] {
        let h = self.size() as f32 / 2.0;
        [self.tile.0 as f32 + h, self.tile.1 as f32 + h]
    }

    /// Within `reach` tiles of tile `t` (a square, like a stop's catchment).
    pub fn near(&self, t: Tile, reach: i64) -> bool {
        let n = self.size() as i64;
        let (x0, z0) = (self.tile.0 as i64 - reach, self.tile.1 as i64 - reach);
        let (x1, z1) = (x0 + n - 1 + 2 * reach, z0 + n - 1 + 2 * reach);
        (x0..=x1).contains(&(t.0 as i64)) && (z0..=z1).contains(&(t.1 as i64))
    }
}

/// How many of each producing industry a world gets, by its area: one more
/// farm for every 768 m square.
fn counts(size: u32, scale: Scale) -> [(IndustryKind, usize); 4] {
    let side = (scale.metres(size as f32) / 768.0) as usize;
    let units = side.max(1) * side.max(1);
    [
        (IndustryKind::Farm, 1 + units),
        (IndustryKind::Mine, 1 + units * 3 / 4),
        (IndustryKind::Smelter, 1 + units / 3),
        (IndustryKind::Factory, 1 + units / 3),
    ]
}

impl Sim {
    pub fn industry(&self, id: IndustryId) -> Option<&Industry> {
        self.industries.iter().find(|i| i.id == id)
    }

    /// The industry with a building on this tile.
    pub fn industry_at(&self, t: Tile) -> Option<&Industry> {
        let i = *self.industry_grid.get(self.idx(t))?;
        (i > 0).then(|| &self.industries[i as usize - 1])
    }

    pub(super) fn rebuild_industry_grid(&mut self) {
        self.industry_grid = vec![0; (self.size * self.size) as usize];
        for (i, ind) in self.industries.iter().enumerate() {
            for t in ind.tiles().collect::<Vec<_>>() {
                let at = (t.1 * self.size + t.0) as usize;
                if let Some(g) = self.industry_grid.get_mut(at) {
                    *g = i as u32 + 1;
                }
            }
        }
    }

    /// Places the world's farms, mines, smelters and factories, and each town's
    /// first depots. Deterministic for a given world.
    pub(super) fn generate_industries(&mut self, world: &World) {
        let mut rng = Rng::new(world.seed ^ 0x1D05_7E15);
        for (kind, want) in counts(world.size, self.scale) {
            let mut placed = 0;
            for _ in 0..3000 {
                if placed == want {
                    break;
                }
                let n = kind.size_at(self.scale);
                if world.size <= n + 4 {
                    break;
                }
                let x = 2 + rng.below(world.size - n - 4);
                let z = 2 + rng.below(world.size - n - 4);
                if self.industry_site_ok(world, (x, z), kind) {
                    self.add_industry(kind, (x, z));
                    placed += 1;
                }
            }
        }
        for id in 0..self.towns.len() as TownId {
            self.add_depots(world, id);
        }
        self.industries_placed = true;
    }

    /// Older saves have no industry: place it now.
    pub fn ensure_industries(&mut self, world: &World) {
        if !self.industries_placed {
            self.generate_industries(world);
            self.changed_layer(super::Layer::Buildings);
        }
    }

    /// A good spot for a producing industry: dry, gentle, empty land with a
    /// clear border, away from towns and other industry.
    fn industry_site_ok(&self, world: &World, t: Tile, kind: IndustryKind) -> bool {
        let n = kind.size_at(self.scale) as i64;
        for dz in -1..=n {
            for dx in -1..=n {
                let (x, z) = (t.0 as i64 + dx, t.1 as i64 + dz);
                if !world.contains(x, z) {
                    return false;
                }
                let c = (x as u32, z as u32);
                if !self.tile_use(c).is_empty() {
                    return false;
                }
                let inside = (0..n).contains(&dx) && (0..n).contains(&dz);
                if inside && (world.tile_is_wet(c.0, c.1) || world.tile_slope(c.0, c.1) > 1.2) {
                    return false;
                }
            }
        }
        let (cx, cz) = (t.0 as f32 + n as f32 / 2.0, t.1 as f32 + n as f32 / 2.0);
        // 60 m clear of a town's edge and 108 m between industries' middles.
        let (clear, apart) = (self.scale.tiles(60.0), self.scale.tiles(108.0));
        let clear_of_towns = self.towns.iter().all(|town| {
            let d = (town.center.0 as f32 - cx).hypot(town.center.1 as f32 - cz);
            d > town.radius as f32 + clear
        });
        let spread = self.industries.iter().all(|o| {
            let c = o.center();
            (c[0] - cx).hypot(c[1] - cz) >= apart
        });
        clear_of_towns && spread
    }

    pub(crate) fn add_industry(&mut self, kind: IndustryKind, tile: Tile) -> IndustryId {
        let id = self.next_industry_id;
        self.next_industry_id += 1;
        let side = kind.size_at(self.scale);
        let n = side as f32 / 2.0;
        let mid = ((tile.0 as f32 + n) as u32, (tile.1 as f32 + n) as u32);
        let town = self.nearest_town(mid).map(|(t, _)| t);
        let base = match town {
            Some(t) => format!("{} {}", self.towns[t as usize].name, kind.name()),
            None => kind.name().to_string(),
        };
        let mut name = base.clone();
        let mut k = 2;
        while self.industries.iter().any(|i| i.name == name) {
            name = format!("{base} {k}");
            k += 1;
        }
        self.industries.push(Industry {
            id,
            kind,
            tile,
            name,
            town,
            stock: 0,
            produced_month: 0,
            produced_last_month: 0,
            transported_month: 0,
            transported_last_month: 0,
            received_month: 0,
            received_last_month: 0,
            carry: 0.0,
            side,
        });
        self.rebuild_industry_grid();
        id
    }

    /// Depots a town should have for its size.
    pub fn depots_wanted(&self, town: TownId) -> usize {
        1 + (self.towns[town as usize].population / PEOPLE_PER_DEPOT) as usize
    }

    /// Opens depots in a town until it has as many as its size calls for. A
    /// depot takes a free tile beside a street, as near the centre as it can.
    /// Returns how many opened.
    pub(super) fn add_depots(&mut self, world: &World, id: TownId) -> usize {
        let have = |s: &Sim| {
            s.industries
                .iter()
                .filter(|i| i.kind == IndustryKind::Depot && i.town == Some(id))
                .count()
        };
        let mut opened = 0;
        while have(self) < self.depots_wanted(id) {
            let town = &self.towns[id as usize];
            let (c, r) = (town.center, town.radius as i64 + 3);
            let mut best: Option<(i64, Tile)> = None;
            for dz in -r..=r {
                for dx in -r..=r {
                    let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                    if !world.contains(x, z) {
                        continue;
                    }
                    let t = (x as u32, z as u32);
                    let d = dx * dx + dz * dz;
                    let free = !self.roads.has(t)
                        && self.house_at(t).is_none()
                        && self.industry_at(t).is_none()
                        && !world.tile_is_wet(t.0, t.1)
                        && world.tile_slope(t.0, t.1) <= 2.0
                        && self.beside_road(t);
                    // Not right beside another depot.
                    let apart = self
                        .industries
                        .iter()
                        .all(|i| i.kind != IndustryKind::Depot || !i.near(t, 2));
                    if free && apart && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, t));
                    }
                }
            }
            let Some((_, t)) = best else { break };
            let did = self.add_industry(IndustryKind::Depot, t);
            // Depots are named for their town, not the nearest one.
            if let Some(ind) = self.industries.iter_mut().find(|i| i.id == did) {
                ind.town = Some(id);
            }
            opened += 1;
        }
        opened
    }

    /// Daily: farms and mines produce; smelters and factories process what
    /// was delivered. Output not taken by a truck stop is lost.
    pub(super) fn industry_day(&mut self) {
        let mut made: Vec<(usize, u32)> = Vec::new();
        for (i, ind) in self.industries.iter_mut().enumerate() {
            let out = match ind.kind {
                IndustryKind::Farm | IndustryKind::Mine => {
                    let f = ind.kind.daily_output() * self.rng.range(0.7, 1.3) + ind.carry;
                    ind.carry = f.fract();
                    f.floor() as u32
                }
                IndustryKind::Smelter | IndustryKind::Factory => {
                    let n = ind.stock.min(PROCESS_PER_DAY);
                    ind.stock -= n;
                    n
                }
                IndustryKind::Depot => 0,
            };
            if out > 0 {
                ind.produced_month += out;
                made.push((i, out));
            }
        }
        for (i, out) in made {
            self.hand_out_cargo(i, out);
        }
    }

    pub(super) fn industry_month(&mut self) {
        for ind in &mut self.industries {
            ind.produced_last_month = std::mem::take(&mut ind.produced_month);
            ind.transported_last_month = std::mem::take(&mut ind.transported_month);
            ind.received_last_month = std::mem::take(&mut ind.received_month);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprints_keep_their_metres_on_the_finer_grid() {
        for kind in [
            IndustryKind::Farm,
            IndustryKind::Mine,
            IndustryKind::Smelter,
            IndustryKind::Factory,
        ] {
            assert_eq!(kind.size_at(Scale::LEGACY), kind.size());
            assert_eq!(kind.size_at(Scale::NEW), kind.size() * 2);
        }
        assert_eq!(IndustryKind::Depot.size_at(Scale::NEW), 1, "a town plot");
        // The same land gets the same number of producers at either scale.
        let old = World::flat_at(1, 5, 1, Scale::LEGACY);
        assert_eq!(counts(old.size, old.scale()), counts(256, Scale::NEW));
        let s = Sim::new(&World::flat(1, 5, 1), 0);
        let farm = s.industries.iter().find(|i| i.kind == IndustryKind::Farm);
        assert_eq!(farm.unwrap().size(), 6);
    }

    #[test]
    fn worlds_get_industry_and_towns_get_depots() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let s = Sim::new(&w, 0);
        for kind in [IndustryKind::Farm, IndustryKind::Mine] {
            assert!(s.industries.iter().any(|i| i.kind == kind), "no {kind:?}");
        }
        for t in &s.towns {
            let depots = s
                .industries
                .iter()
                .filter(|i| i.kind == IndustryKind::Depot && i.town == Some(t.id))
                .count();
            assert!(depots >= 1, "{} has no depot", t.name);
        }
        // Buildings block roads and are found by tile.
        let farm = s
            .industries
            .iter()
            .find(|i| i.kind == IndustryKind::Farm)
            .unwrap();
        let inside = (farm.tile.0 + 1, farm.tile.1 + 1);
        assert_eq!(s.industry_at(inside).map(|i| i.id), Some(farm.id));
        assert!(s.road_tile_cost(&w, inside).is_err());
        // The same world gets the same industry.
        let again = Sim::new(&w, 0);
        let tiles = |s: &Sim| s.industries.iter().map(|i| i.tile).collect::<Vec<_>>();
        assert_eq!(tiles(&s), tiles(&again));
    }

    #[test]
    fn farms_produce_every_day() {
        let w = World::generate_with_id(1, 42, 1, 1);
        let mut s = Sim::new(&w, 0);
        for _ in 0..10 * super::super::TICKS_PER_DAY {
            s.step(&w);
        }
        let farm = s
            .industries
            .iter()
            .find(|i| i.kind == IndustryKind::Farm)
            .unwrap();
        assert!(
            (40..=80).contains(&farm.produced_month),
            "{}",
            farm.produced_month
        );
    }
}
