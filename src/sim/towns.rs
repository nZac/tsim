//! Towns: a name, a centre, streets and buildings full of people who want to
//! travel. They are laid out when a world is made, from its seed.
//!
//! Every building stands on one lot (a tile) in a `Zone`: homes, shops,
//! offices or industry. A building grows through tiers (cottage, terrace,
//! apartment block; shop, high street; ...) as its town is served and wants
//! more of its zone (see `growth.rs`). Homes hold residents, the rest jobs;
//! both make and attract passengers. Sizes are in metres through the world's
//! `Scale`, so a finer grid gets the same towns on more, smaller lots.

use super::Sim;
use super::authority::{Act, Permit};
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
    /// Street spacing in tiles: side streets run every `block` tiles from the
    /// centre (0 in older saves: `block()` reads it as 3).
    #[serde(default)]
    pub block: u8,
    /// Population at the start of last month's growth, to show the change.
    #[serde(default)]
    pub population_before: u32,
}

impl Town {
    /// Tiles between parallel streets.
    pub fn block(&self) -> i64 {
        if self.block == 0 {
            3
        } else {
            self.block as i64
        }
    }

    /// How well the town is served, 0 and up: the share of its people who
    /// boarded last month, plus a little for food and goods delivered.
    pub fn service(&self) -> f32 {
        let pop = self.population.max(1) as f32;
        self.boarded_last_month as f32 / pop + 0.3 * self.supplied_last_month as f32 / pop
    }

    /// Whether anyone carried anything for the town last month.
    pub fn served(&self) -> bool {
        self.boarded_last_month > 0 || self.supplied_last_month > 0
    }
}

/// What a lot is for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    #[default]
    Residential,
    Commercial,
    Office,
    Industrial,
}

impl Zone {
    pub const COUNT: usize = 4;
    pub const ALL: [Zone; Zone::COUNT] = [
        Zone::Residential,
        Zone::Commercial,
        Zone::Office,
        Zone::Industrial,
    ];

    /// "HOMES": for lists.
    pub fn label(self) -> &'static str {
        match self {
            Zone::Residential => "HOMES",
            Zone::Commercial => "SHOPS",
            Zone::Office => "OFFICES",
            Zone::Industrial => "INDUSTRY",
        }
    }

    /// The building tiers of the zone, smallest first: name and how many
    /// people (residents, or jobs) one holds on a 12 m lot.
    pub fn tiers(self) -> &'static [(&'static str, u16)] {
        match self {
            Zone::Residential => &[("COTTAGE", 16), ("TERRACE", 48), ("APARTMENT BLOCK", 140)],
            Zone::Commercial => &[("SHOP", 10), ("HIGH STREET", 36)],
            Zone::Office => &[("OFFICE", 40), ("OFFICE TOWER", 120)],
            Zone::Industrial => &[("WORKSHOP", 14), ("WORKS", 40)],
        }
    }

    /// The top tier's index.
    pub fn top_tier(self) -> u8 {
        self.tiers().len() as u8 - 1
    }
}

/// A building on one lot. (Called a house for history: it may be a shop, an
/// office or a works; `zone` says which.)
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct House {
    pub tile: Tile,
    pub town: TownId,
    /// Residents (homes only).
    pub population: u16,
    /// Picks colours and shape when drawn.
    pub style: u8,
    #[serde(default)]
    pub zone: Zone,
    /// Index into `zone.tiers()`. Older saves load 0 and `adopt_buildings`
    /// raises it to fit the residents.
    #[serde(default)]
    pub tier: u8,
    /// Jobs (shops, offices and industry).
    #[serde(default)]
    pub jobs: u16,
}

impl House {
    /// Everyone there in a day, residents and workers: they make and attract trips.
    pub fn people(&self) -> u32 {
        self.population as u32 + self.jobs as u32
    }

    /// Residents for homes, jobs for the rest.
    pub fn occupants(&self) -> u16 {
        match self.zone {
            Zone::Residential => self.population,
            _ => self.jobs,
        }
    }

    fn occupants_mut(&mut self) -> &mut u16 {
        match self.zone {
            Zone::Residential => &mut self.population,
            _ => &mut self.jobs,
        }
    }

    /// The tier's name: "TERRACE".
    pub fn tier_name(&self) -> &'static str {
        let tiers = self.zone.tiers();
        tiers[(self.tier as usize).min(tiers.len() - 1)].0
    }
}

/// Lot capacities are for 12 m lots; a lot of another size holds people in
/// proportion to its area.
const LOT_M: f32 = 12.0;

/// Town radii when laid out, in metres: villages, towns and the odd city.
const VILLAGE_M: f32 = 36.0;
const TOWN_M: f32 = 60.0;
const CITY_M: f32 = 84.0;
/// How far a town may grow from its centre, in metres.
pub const MAX_RADIUS_M: f32 = 240.0;
/// Street spacing, in metres (a block is 36 or 48 m between streets).
const BLOCK_M: f32 = 36.0;

/// Share of the town's radius that is its centre (shops and offices) and
/// where its outskirts (industry) begin.
pub const CORE: f32 = 0.35;
pub const OUTSKIRTS: f32 = 0.8;

/// Jobs a town wants per resident, by zone (homes: none).
pub const JOBS_PER_RESIDENT: [f32; Zone::COUNT] = [0.0, 0.2, 0.15, 0.1];
/// Towns want offices only from this many people.
pub const OFFICE_TOWN: u32 = 600;
/// Homes are always wanted a little, and more where jobs outnumber workers
/// (half the residents work).
const HOMES_BASE_DEMAND: i32 = 20;
/// Tonnes of food and goods a month a town takes: per resident, and per shop job.
pub const FREIGHT_PER_RESIDENT: f32 = 0.05;
pub const FREIGHT_PER_SHOP_JOB: f32 = 0.5;

/// A town's buildings counted up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TownStats {
    /// Lots by zone.
    pub lots: [u32; Zone::COUNT],
    /// Lots by zone and tier.
    pub tiers: [[u32; 3]; Zone::COUNT],
    pub residents: u32,
    /// Jobs by zone (homes: 0).
    pub jobs: [u32; Zone::COUNT],
}

impl TownStats {
    pub fn add(&mut self, h: &House) {
        let z = h.zone as usize;
        self.lots[z] += 1;
        self.tiers[z][(h.tier as usize).min(2)] += 1;
        self.residents += h.population as u32;
        self.jobs[z] += h.jobs as u32;
    }

    pub fn remove(&mut self, h: &House) {
        let z = h.zone as usize;
        self.lots[z] -= 1;
        self.tiers[z][(h.tier as usize).min(2)] -= 1;
        self.residents -= h.population as u32;
        self.jobs[z] -= h.jobs as u32;
    }

    pub fn total_jobs(&self) -> u32 {
        self.jobs.iter().sum()
    }

    /// How much the town wants more of each zone: jobs short of its target for
    /// shops, offices and industry; for homes a base plus the jobs going
    /// unfilled. Positive means wanted.
    pub fn demand(&self) -> [i32; Zone::COUNT] {
        let r = self.residents;
        let mut d = [0i32; Zone::COUNT];
        for z in [Zone::Commercial, Zone::Office, Zone::Industrial] {
            let mut want = (r as f32 * JOBS_PER_RESIDENT[z as usize]) as i32;
            if z == Zone::Office && r < OFFICE_TOWN {
                want = 0;
            }
            d[z as usize] = want - self.jobs[z as usize] as i32;
        }
        d[0] = HOMES_BASE_DEMAND + (2 * self.total_jobs() as i32 - r as i32).max(0);
        d
    }

    /// The zone the town wants most.
    pub fn most_wanted(&self) -> Zone {
        let d = self.demand();
        Zone::ALL
            .into_iter()
            .max_by_key(|&z| (d[z as usize], std::cmp::Reverse(z as usize)))
            .unwrap_or_default()
    }

    /// Tonnes of food and goods a month the town takes.
    pub fn freight_wanted(&self) -> u32 {
        (self.residents as f32 * FREIGHT_PER_RESIDENT
            + self.jobs[Zone::Commercial as usize] as f32 * FREIGHT_PER_SHOP_JOB)
            .round() as u32
    }
}

/// The zones a lot may take by how far out it is (0 centre, 1 edge).
pub fn zones_allowed(d: f32) -> &'static [Zone] {
    if d < CORE {
        &[Zone::Residential, Zone::Commercial, Zone::Office]
    } else if d < OUTSKIRTS {
        &[Zone::Residential, Zone::Commercial]
    } else {
        &[Zone::Residential, Zone::Industrial]
    }
}

/// The zone for a new building `d` of the way out: whichever allowed zone the
/// town wants most (homes on a tie).
pub fn pick_zone(stats: &TownStats, d: f32) -> Zone {
    let demand = stats.demand();
    let mut best = Zone::Residential;
    for &z in zones_allowed(d) {
        if demand[z as usize] > demand[best as usize] {
            best = z;
        }
    }
    best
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
                    world.contains(tx, tz) && self.site_free(world, (tx as u32, tz as u32), 1.6)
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
            // Mostly villages, some towns, the odd city (12 m steps).
            let radius_m = match rng.unit() {
                u if u < 0.15 => CITY_M + 12.0 * rng.below(3) as f32,
                u if u < 0.5 => TOWN_M + 12.0 * rng.below(2) as f32,
                _ => VILLAGE_M + 12.0 * rng.below(2) as f32,
            };
            let radius = self.scale.tiles(radius_m).round().max(2.0) as u32;
            let block_m = BLOCK_M + 12.0 * rng.below(2) as f32;
            let block = self.scale.tiles(block_m).round().clamp(2.0, 255.0) as u8;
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
                block,
                population_before: 0,
            });
            self.lay_streets(world, id);
            self.fill_houses(world, id, &mut rng);
        }
        self.recount_population();
        for t in &mut self.towns {
            t.population_before = t.population;
        }
    }

    /// A grid of streets: a main cross through the centre, then side streets every
    /// few tiles, shorter further out so the town is roughly round.
    fn lay_streets(&mut self, world: &World, id: TownId) {
        let town = &self.towns[id as usize];
        let (c, r) = (town.center, town.radius as i64);
        let block = town.block();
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
            if !self.site_free(world, start, ROAD_MAX_SLOPE) {
                continue;
            }
            self.roads.place(start, Owner::Town);
            for d in [dir, dir.opposite()] {
                let mut at = start;
                for _ in 0..reach {
                    let Some(next) = step(at, d, world.size) else {
                        break;
                    };
                    if !self.site_free(world, next, ROAD_MAX_SLOPE) {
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

    /// Buildings on free tiles beside the streets: denser and fuller near the
    /// centre, homes first and then shops, offices and works as the town
    /// wants them.
    fn fill_houses(&mut self, world: &World, id: TownId, rng: &mut Rng) {
        let town = &self.towns[id as usize];
        let (c, r) = (town.center, town.radius as i64 + 1);
        let big = self.scale.metres(town.radius as f32) / 108.0;
        let area = self.lot_area();
        // Only cities start with apartment blocks; elsewhere terraces at most.
        let top = if self.scale.metres(town.radius as f32) >= CITY_M {
            2
        } else {
            1
        };
        let most = self.lot_capacity(Zone::Residential, top);
        // Nearest the centre first, so the core fills before the edge and
        // shops go where the people already are.
        let mut lots: Vec<(i64, i64)> = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                lots.push((dx, dz));
            }
        }
        lots.sort_by_key(|&(dx, dz)| (dx * dx + dz * dz, dz, dx));
        let mut stats = TownStats::default();
        // Homes first (people come before shops), then the rest by demand.
        let mut placed: Vec<usize> = Vec::new();
        for (dx, dz) in lots {
            let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
            if !world.contains(x, z) {
                continue;
            }
            let t = (x as u32, z as u32);
            let d = (dx as f32).hypot(dz as f32) / r as f32;
            if d > 1.0 || !self.tile_use(t).is_empty() {
                continue;
            }
            if !self.site_free(world, t, 2.0) || !self.beside_road(t) {
                continue;
            }
            if self.on_street_grid(id, t) {
                continue;
            }
            if !rng.chance(0.92 - 0.45 * d) {
                continue;
            }
            let centre = 1.0 - d;
            let pop = (6.0 + 60.0 * centre * centre * (0.5 + big)) * rng.range(0.6, 1.3) * area;
            let pop = (pop.round().max(3.0) as u16).min(most);
            let style = rng.below(256) as u8;
            let mut h = House {
                tile: t,
                town: id,
                population: pop,
                style,
                zone: Zone::Residential,
                tier: 0,
                jobs: 0,
            };
            self.fit_tier(&mut h);
            stats.add(&h);
            placed.push(self.houses.len());
            self.add_house(h);
        }
        // Then turn homes into shops, offices and works, centre out, while
        // the town wants them.
        for i in placed {
            let mut h = self.houses[i].clone();
            let (dx, dz) = (h.tile.0 as f32 - c.0 as f32, h.tile.1 as f32 - c.1 as f32);
            let zone = pick_zone(&stats, dx.hypot(dz) / r as f32);
            if zone == Zone::Residential {
                continue;
            }
            stats.remove(&h);
            // A new shop, office or works starts small.
            h.jobs = h.population.min(self.lot_capacity(zone, 0));
            (h.population, h.zone, h.tier) = (0, zone, 0);
            stats.add(&h);
            self.houses[i] = h;
        }
    }

    /// Whether `t` lies on one of town `id`'s grid lines (a whole number of
    /// blocks from the centre across or along): kept for streets, never built on.
    pub fn on_street_grid(&self, id: TownId, t: Tile) -> bool {
        let town = &self.towns[id as usize];
        let b = town.block();
        let (dx, dz) = (
            t.0 as i64 - town.center.0 as i64,
            t.1 as i64 - town.center.1 as i64,
        );
        dx.rem_euclid(b) == 0 || dz.rem_euclid(b) == 0
    }

    /// How many people a lot holds compared with a 12 m one.
    pub fn lot_area(&self) -> f32 {
        let m = self.scale.metres_per_tile / LOT_M;
        m * m
    }

    /// People (residents or jobs) a building of `zone` and `tier` holds here.
    pub fn lot_capacity(&self, zone: Zone, tier: u8) -> u16 {
        let tiers = zone.tiers();
        let cap = tiers[(tier as usize).min(tiers.len() - 1)].1 as f32;
        (cap * self.lot_area()).round().max(2.0) as u16
    }

    /// Raises a building's tier until it holds its occupants (and trims them
    /// to the top tier's capacity).
    pub(super) fn fit_tier(&self, h: &mut House) {
        while h.tier < h.zone.top_tier() && h.occupants() > self.lot_capacity(h.zone, h.tier) {
            h.tier += 1;
        }
        let cap = self.lot_capacity(h.zone, h.tier);
        let o = h.occupants_mut();
        *o = (*o).min(cap);
    }

    /// Older saves: every building was a home without a tier. Fits tiers to
    /// the residents (keeping them all) and starts the growth figures.
    pub(super) fn adopt_buildings(&mut self) {
        for i in 0..self.houses.len() {
            let mut h = self.houses[i].clone();
            if h.tier == 0 {
                while h.tier < h.zone.top_tier()
                    && h.occupants() > self.lot_capacity(h.zone, h.tier)
                {
                    h.tier += 1;
                }
                self.houses[i].tier = h.tier;
            }
        }
        for t in &mut self.towns {
            if t.population_before == 0 {
                t.population_before = t.population;
            }
        }
    }

    /// A town's buildings counted up by zone and tier.
    pub fn town_stats(&self, id: TownId) -> TownStats {
        let mut s = TownStats::default();
        for h in self.houses.iter().filter(|h| h.town == id) {
            s.add(h);
        }
        s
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

    /// `Command::DemolishHouse`: what knocking down the building on `t` costs,
    /// including any fine the town council imposes on `company`.
    pub(super) fn quote_demolish(&self, company: CompanyId, t: Tile) -> Result<Money, Refusal> {
        let Some(h) = self.house_at(t) else {
            return Err(Refusal::at("NO HOUSE HERE", t));
        };
        self.authority_check(company, t, Permit::Demolish)?;
        let people = h.people().min(u16::MAX as u32) as u16;
        Ok(self.demolish_cost(people) + self.demolition_fine(company, h))
    }

    /// Knocks the building down: its people leave, the public thinks less of
    /// the company (news if that turns them against it), and the town council
    /// marks it down and fines it (news). Rivals are treated the same.
    pub(super) fn apply_demolish(&mut self, company: CompanyId, t: Tile) {
        let fine = self
            .house_at(t)
            .map_or(0, |h| self.demolition_fine(company, h));
        let h = self.remove_house(t).expect("quoted");
        let people = h.people().min(u16::MAX as u32) as u16;
        let c = self.company_mut(company);
        let before = c.opinion;
        c.opinion = c.opinion.saturating_sub(demolish_opinion(people));
        if before >= OPINION_LOW && c.opinion < OPINION_LOW {
            let text = format!(
                "{} RESIDENTS TURN AGAINST {}: FEWER WILL RIDE ITS BUSES",
                self.towns[h.town as usize].name,
                self.company(company).name
            );
            self.post(super::news::NewsKind::Warning, text, Some(company), Some(t));
        }
        if fine > 0 {
            let text = format!(
                "{} FINES {} {} FOR DEMOLISHING A {}",
                self.towns[h.town as usize].name,
                self.company(company).name,
                super::economy::fmt_money(fine),
                h.tier_name()
            );
            self.post(super::news::NewsKind::Warning, text, Some(company), Some(t));
        }
        let points = Act::Demolish { people: h.people() }.points();
        self.adjust_rating(h.town, company, points);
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
