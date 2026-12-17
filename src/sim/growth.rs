//! Town growth: towns grow every month, much faster when they are served.
//! Buildings fill up and climb through their tiers (cottage, terrace,
//! apartment block; shop, high street; office, office tower; workshop, works)
//! where the town is served well enough and wants more of their zone; new
//! buildings go up beside the streets in the zone the town wants most; and
//! once it runs out of room the town extends its own street grid.

use super::news::NewsKind;
use super::rng::Rng;
use super::roads::{Dir, Owner, Tile, step};
use super::tile_use::TileUse;
use super::towns::{House, MAX_RADIUS_M, TownId, TownStats, Zone, pick_zone};
use super::{Layer, Sim};
use crate::world::World;

/// Population milestones that make the news.
const MILESTONES: [u32; 6] = [500, 1000, 2000, 5000, 10000, 20000];

/// What a building needs to go up to `tier` (0-based) in its zone:
/// closeness to the centre (0 edge, 1 centre), the town's population, and its
/// service (`Town::service`: share of people who rode last month, more or
/// less). `served` means anything at all was carried for it last month.
pub struct TierNeeds {
    pub centre: f32,
    pub population: u32,
    pub service: f32,
    pub served: bool,
}

/// The needs for each zone's tiers above the first.
pub fn tier_needs(zone: Zone, tier: u8) -> TierNeeds {
    let n = |centre, population, service, served| TierNeeds {
        centre,
        population,
        service,
        served,
    };
    match (zone, tier) {
        (Zone::Residential, 1) => n(0.3, 150, 0.0, true),
        (Zone::Residential, _) => n(0.45, 2500, 0.05, true),
        (Zone::Commercial, _) => n(0.0, 400, 0.02, true),
        (Zone::Office, _) => n(0.5, 3000, 0.05, true),
        (Zone::Industrial, _) => n(0.0, 400, 0.0, true),
    }
}

/// Unserved towns still let terraces go up right in the middle.
const UNSERVED_TERRACE_CENTRE: f32 = 0.7;

impl Sim {
    /// Monthly growth for every town (after the month's figures roll over).
    pub(super) fn grow_towns(&mut self, world: &World) {
        let mut rng = Rng::new(self.rng.next_u64());
        for id in 0..self.towns.len() as TownId {
            let before = self.towns[id as usize].population;
            self.towns[id as usize].population_before = before;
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
        // Buildings filled up even where none were built: redraw them.
        self.changed_layer(Layer::Buildings);
    }

    fn grow_town(&mut self, world: &World, id: TownId, rng: &mut Rng) {
        let mut stats = self.town_stats(id);
        let town = &self.towns[id as usize];
        let pop = town.population.max(1) as f32;
        // Share of the town that took a bus last month.
        let riders = town.boarded_last_month as f32 / pop;
        // Food and goods help too, up to what the town takes.
        let supplied = town.supplied_last_month.min(stats.freight_wanted()) as f32 / pop;
        let served = town.served();
        // An unserved town grows a lot or so a month at best; a well-served
        // one up to a dozen.
        let tries = if served {
            let base = 2 + (riders * 40.0).min(10.0) as u32 + (supplied * 30.0).min(4.0) as u32;
            (base as i64 * self.difficulty.rules().growth_pct + 50).div_euclid(100) as u32
        } else {
            rng.chance(0.6) as u32
        };
        let (c, r) = (town.center, town.radius as i64 + 1);
        for _ in 0..tries {
            let mut grown = false;
            // A few random spots in reach; the first that can take more.
            for k in 0..12 {
                // Every other look is in the inner half: centres densify.
                let reach = if k % 2 == 0 { r } else { (r / 2).max(2) };
                let dx = rng.below((2 * reach + 1) as u32) as i64 - reach;
                let dz = rng.below((2 * reach + 1) as u32) as i64 - reach;
                let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                let d = (dx as f32).hypot(dz as f32) / r as f32;
                if d > 1.0 || !world.contains(x, z) {
                    continue;
                }
                let t = (x as u32, z as u32);
                if let Some(i) = self.house_index(t) {
                    if self.houses[i].town == id && self.grow_building(i, d, &mut stats, rng) {
                        grown = true;
                        break;
                    }
                } else if self.free_for_house(world, t) && !self.on_street_grid(id, t) {
                    let zone = pick_zone(&stats, d);
                    let first = 3 + rng.below(6) as u16;
                    let first = first.min(self.lot_capacity(zone, 0));
                    let (population, jobs) = match zone {
                        Zone::Residential => (first, 0),
                        _ => (0, first),
                    };
                    let h = House {
                        tile: t,
                        town: id,
                        population,
                        style: rng.below(256) as u8,
                        zone,
                        tier: 0,
                        jobs,
                    };
                    stats.add(&h);
                    self.add_house(h);
                    self.changed_layer(Layer::Buildings);
                    grown = true;
                    break;
                }
            }
            if !grown {
                // Full: the town lays more streets.
                self.extend_streets(world, id, rng);
                break;
            }
        }
    }

    /// Grows building `i`, `d` of the way out from its town's centre: more
    /// people up to its tier's capacity (jobs only while the town wants
    /// them), then up a tier when the town allows. Whether it changed.
    fn grow_building(&mut self, i: usize, d: f32, stats: &mut TownStats, rng: &mut Rng) -> bool {
        let mut h = self.houses[i].clone();
        if h.zone != Zone::Residential && stats.demand()[h.zone as usize] <= 0 {
            return false;
        }
        let cap = self.lot_capacity(h.zone, h.tier);
        let more = 2 + rng.below(6) as u16;
        if h.occupants() < cap {
            stats.remove(&h);
            let o = match h.zone {
                Zone::Residential => &mut h.population,
                _ => &mut h.jobs,
            };
            *o = (*o + more).min(cap);
        } else if let Some(zone) = self.redevelop_as(&h, d, stats) {
            // The homes give way to shops or offices; their people move out.
            stats.remove(&h);
            h.jobs = more.min(self.lot_capacity(zone, 0));
            (h.population, h.zone, h.tier) = (0, zone, 0);
            self.changed_layer(Layer::Buildings);
        } else if self.may_upgrade(&h, 1.0 - d) {
            stats.remove(&h);
            h.tier += 1;
            let cap = self.lot_capacity(h.zone, h.tier);
            let o = match h.zone {
                Zone::Residential => &mut h.population,
                _ => &mut h.jobs,
            };
            *o = (*o + more).min(cap);
            self.changed_layer(Layer::Buildings);
        } else {
            return false;
        }
        stats.add(&h);
        self.houses[i] = h;
        true
    }

    /// A full home `d` of the way out that the town would rather have as
    /// shops or offices (it wants that zone more than homes, by at least a
    /// tier-one building's worth): the zone to rebuild it as. Apartment
    /// blocks stay.
    fn redevelop_as(&self, h: &House, d: f32, stats: &TownStats) -> Option<Zone> {
        if h.zone != Zone::Residential || h.tier >= Zone::Residential.top_tier() {
            return None;
        }
        let zone = pick_zone(stats, d);
        let demand = stats.demand();
        let enough = demand[zone as usize]
            >= demand[Zone::Residential as usize] + self.lot_capacity(zone, 1) as i32;
        (zone != Zone::Residential && zone != Zone::Industrial && enough).then_some(zone)
    }

    /// Whether a full building `centre` of the way in may go up a tier.
    pub fn may_upgrade(&self, h: &House, centre: f32) -> bool {
        if h.tier >= h.zone.top_tier() {
            return false;
        }
        let town = &self.towns[h.town as usize];
        let need = tier_needs(h.zone, h.tier + 1);
        let served = town.served()
            || (h.zone == Zone::Residential && h.tier == 0 && centre >= UNSERVED_TERRACE_CENTRE);
        centre >= need.centre
            && town.population >= need.population
            && town.service() >= need.service
            && (served || !need.served)
    }

    fn house_index(&self, t: Tile) -> Option<usize> {
        self.tile_use(t).house
    }

    /// A dry, gentle, empty tile beside a road.
    fn free_for_house(&self, world: &World, t: Tile) -> bool {
        self.tile_use(t).is_empty() && self.site_free(world, t, 2.0) && self.beside_road(t)
    }

    /// Lays one more street of the town's grid, up to a block long: a dead
    /// end carried on, or a side street off a grid line. Nearest the centre
    /// first, so the town fills in before it spreads. Streets go only on
    /// empty land (never over company road, stops, rail or buildings) and
    /// join only other town streets. Whether any was laid.
    pub(super) fn extend_streets(&mut self, world: &World, id: TownId, rng: &mut Rng) -> bool {
        let town = &self.towns[id as usize];
        let (c, r, block) = (town.center, town.radius as i64 + 1, town.block());
        let mut starts: Vec<(i64, Tile, Dir)> = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                let (x, z) = (c.0 as i64 + dx, c.1 as i64 + dz);
                if !world.contains(x, z) {
                    continue;
                }
                let t = (x as u32, z as u32);
                if self.roads.owner(t) != Some(Owner::Town) || self.station_at(t).is_some() {
                    continue;
                }
                let links: Vec<Dir> = Dir::ALL
                    .into_iter()
                    .filter(|&d| self.roads.connects(t, d))
                    .collect();
                for d in Dir::ALL {
                    if links.contains(&d) {
                        continue;
                    }
                    // A street running east-west lies on a grid line when its
                    // z is a whole number of blocks from the centre.
                    let on_grid = match d {
                        Dir::E | Dir::W => dz.rem_euclid(block) == 0,
                        Dir::N | Dir::S => dx.rem_euclid(block) == 0,
                    };
                    let dead_end = links.len() == 1 && links[0] == d.opposite();
                    if !(on_grid || dead_end) {
                        continue;
                    }
                    if let Some(n) = step(t, d, self.size)
                        && self.street_can_take(world, id, n)
                    {
                        starts.push((dx * dx + dz * dz, t, d));
                    }
                }
            }
        }
        if starts.is_empty() {
            return false;
        }
        starts.sort_by_key(|&(d2, t, d)| (d2, t.1, t.0, d as u8));
        let pick = rng.below(starts.len().min(4) as u32) as usize;
        let (_, mut at, dir) = starts[pick];
        let mut laid = 0;
        for _ in 0..block {
            let Some(next) = step(at, dir, self.size) else {
                break;
            };
            if !self.street_can_take(world, id, next) {
                // Join a town street it runs into, then stop.
                if self.joins_town_street(next) {
                    self.roads.link(at, next);
                }
                break;
            }
            self.roads.place(next, Owner::Town);
            self.roads.link(at, next);
            laid += 1;
            at = next;
            if self.joins_town_street_beyond(at, dir) {
                break;
            }
        }
        if laid > 0 {
            // The town now reaches as far as its new street.
            let reach = (at.0 as f32 - c.0 as f32).hypot(at.1 as f32 - c.1 as f32);
            let max = self.scale.tiles(MAX_RADIUS_M).round() as u32;
            let t = &mut self.towns[id as usize];
            t.radius = t.radius.max(reach.ceil() as u32).min(max.max(t.radius));
            self.changed_layer(Layer::Roads);
        }
        laid > 0
    }

    /// Whether a new town street may go on `t`: empty dry land (nothing on
    /// any layer: no road, stop, rail, building) within the town's furthest
    /// reach.
    fn street_can_take(&self, world: &World, id: TownId, t: Tile) -> bool {
        let town = &self.towns[id as usize];
        let max = self.scale.tiles(MAX_RADIUS_M);
        let d = (t.0 as f32 - town.center.0 as f32).hypot(t.1 as f32 - town.center.1 as f32);
        d <= max
            && self.tile_use(t) == TileUse::default()
            && self.site_free(world, t, super::economy::ROAD_MAX_SLOPE)
    }

    /// A plain town street (no stop on it) that a new street may join.
    fn joins_town_street(&self, t: Tile) -> bool {
        let u = self.tile_use(t);
        self.roads.owner(t) == Some(Owner::Town)
            && u == TileUse {
                road: true,
                ..TileUse::default()
            }
    }

    /// After laying `at`, links it to the town street just ahead if there is
    /// one (closing a block); whether it did.
    fn joins_town_street_beyond(&mut self, at: Tile, dir: Dir) -> bool {
        match step(at, dir, self.size) {
            Some(n) if self.joins_town_street(n) => {
                self.roads.link(at, n);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::command::Command;
    use crate::sim::company::PLAYER;

    /// Runs `months` of growth with town `t` served: a third of its people
    /// ride and it gets the food and goods it wants.
    fn grow_served(w: &World, s: &mut Sim, t: usize, months: u32) {
        for _ in 0..months {
            s.towns[t].boarded_last_month = s.towns[t].population / 3;
            s.towns[t].supplied_last_month = s.town_stats(t as TownId).freight_wanted();
            s.grow_towns(w);
        }
    }

    #[test]
    fn served_towns_grow_faster() {
        let w = World::flat(2, 9, 1);
        let mut a = Sim::new(&w, 0);
        let mut b = a.clone();
        let t = 0usize;
        let start = a.towns[t].population;
        for _ in 0..24 {
            // Town 0 in `b` has a third of its people riding every month.
            b.towns[t].boarded_last_month = b.towns[t].population / 3;
            a.grow_towns(&w);
            b.grow_towns(&w);
        }
        let (pa, pb) = (a.towns[t].population, b.towns[t].population);
        assert!(pa >= start, "{pa} < {start}");
        assert!(pb > pa + 100, "served {pb} vs unserved {pa}");
    }

    #[test]
    fn buildings_climb_tiers_only_where_served() {
        let w = World::flat(2, 9, 1);
        let mut a = Sim::new(&w, 0);
        let mut b = a.clone();
        let t = 0;
        let tier = |s: &Sim, z: Zone, k: u8| {
            s.houses
                .iter()
                .filter(|h| h.town == t as TownId && h.zone == z && h.tier >= k)
                .count()
        };
        for _ in 0..120 {
            a.towns[t].boarded_last_month = 0;
            a.towns[t].supplied_last_month = 0;
            a.grow_towns(&w);
        }
        grow_served(&w, &mut b, t, 120);
        // Every building holds no more than its tier allows.
        for h in &b.houses {
            assert!(h.occupants() <= b.lot_capacity(h.zone, h.tier) || h.tier == 0);
        }
        assert!(tier(&b, Zone::Residential, 1) > 0, "terraces when served");
        let apartments = tier(&b, Zone::Residential, 2);
        assert!(apartments > 0, "apartment blocks when served");
        assert!(tier(&a, Zone::Residential, 2) < apartments);
        let stats = b.town_stats(t as TownId);
        assert!(
            stats.lots[Zone::Commercial as usize] > 0,
            "shops: {stats:?}"
        );
        assert!(stats.total_jobs() > 0);
        assert!(
            tier(&b, Zone::Commercial, 1) > 0,
            "a high street: {stats:?}"
        );
    }

    #[test]
    fn tier_needs_gate_on_service_and_size() {
        let w = World::flat(2, 9, 1);
        let mut s = Sim::new(&w, 0);
        let i = s
            .houses
            .iter()
            .position(|h| h.zone == Zone::Residential && h.tier == 0)
            .unwrap();
        let mut h = s.houses[i].clone();
        let town = h.town as usize;
        h.population = s.lot_capacity(Zone::Residential, 0);
        s.towns[town].population = tier_needs(Zone::Residential, 2).population;
        s.towns[town].boarded_last_month = 0;
        s.towns[town].supplied_last_month = 0;
        assert!(!s.may_upgrade(&h, 0.5), "unserved: no terrace off-centre");
        assert!(
            s.may_upgrade(&h, 0.9),
            "unserved: terraces right in the middle"
        );
        s.towns[town].boarded_last_month = 300;
        assert!(s.may_upgrade(&h, 0.5));
        h.tier = 1;
        assert!(s.may_upgrade(&h, 0.6), "riders: apartments near the centre");
        assert!(!s.may_upgrade(&h, 0.2), "not on the edge");
        h.tier = Zone::Residential.top_tier();
        assert!(!s.may_upgrade(&h, 1.0));
    }

    #[test]
    fn towns_want_jobs_in_proportion_to_people() {
        let mut st = TownStats {
            residents: 1000,
            ..TownStats::default()
        };
        let d = st.demand();
        assert_eq!(d[Zone::Commercial as usize], 200);
        assert_eq!(d[Zone::Office as usize], 150);
        assert_eq!(d[Zone::Industrial as usize], 100);
        assert_eq!(st.most_wanted(), Zone::Commercial);
        assert_eq!(pick_zone(&st, 0.1), Zone::Commercial);
        assert_eq!(
            pick_zone(&st, 0.9),
            Zone::Industrial,
            "industry on the outskirts"
        );
        st.jobs[Zone::Commercial as usize] = 300;
        st.jobs[Zone::Office as usize] = 200;
        st.jobs[Zone::Industrial as usize] = 100;
        assert_eq!(pick_zone(&st, 0.1), Zone::Residential, "enough jobs: homes");
        assert!(st.freight_wanted() > 50 + 100);
        // Small towns want no offices.
        st.residents = 100;
        assert!(st.demand()[Zone::Office as usize] <= 0);
    }

    /// A town road tile's owner and links, for checking nothing else changed.
    fn company_tiles(s: &Sim) -> Vec<(Tile, u8, Owner)> {
        s.roads
            .tiles()
            .filter(|(_, _, o)| *o != Owner::Town)
            .collect()
    }

    #[test]
    fn towns_extend_their_street_grid_around_company_property() {
        let w = World::flat(2, 9, 1);
        let mut s = Sim::new(&w, 0);
        let t = 0;
        let (c, r) = (s.towns[t].center, s.towns[t].radius);
        // The player rings the town with road just outside it, with a stop.
        let ring = r + 3;
        let (x0, z0) = (c.0 - ring, c.1 - ring);
        let (x1, z1) = (c.0 + ring, c.1 + ring);
        for path in [
            crate::sim::roads::l_path((x0, z0), (x1, z0)),
            crate::sim::roads::l_path((x1, z0), (x1, z1)),
        ] {
            let path: Vec<Tile> = path.into_iter().filter(|&t| !s.roads.has(t)).collect();
            for t in path {
                let _ = s.apply(&w, PLAYER, &Command::BuildRoad { path: vec![t] });
            }
        }
        let mine = company_tiles(&s);
        assert!(!mine.is_empty());
        let stop = mine
            .iter()
            .find(|(t, _, _)| {
                s.quote(&w, PLAYER, &Command::BuildStation { tile: *t })
                    .is_ok()
            })
            .map(|m| m.0);
        if let Some(stop) = stop {
            s.apply(&w, PLAYER, &Command::BuildStation { tile: stop })
                .unwrap();
        }
        let stations = s.stations.clone();
        let town_tiles = |s: &Sim| {
            s.roads
                .tiles()
                .filter(|(_, _, o)| *o == Owner::Town)
                .count()
        };
        let before = town_tiles(&s);
        let mut rng = Rng::new(7);
        let mut laid = 0;
        for _ in 0..80 {
            laid += s.extend_streets(&w, t as TownId, &mut rng) as u32;
        }
        assert!(laid > 5, "laid {laid} streets");
        assert!(town_tiles(&s) > before);
        assert!(s.towns[t].radius > r, "the town reaches further");
        // Company road and stops are untouched: same tiles, owners and links.
        assert_eq!(company_tiles(&s), mine);
        assert_eq!(s.stations.len(), stations.len());
        // New streets lie on the town's grid or carry an old one on.
        let block = s.towns[t].block();
        for (tile, links, o) in s.roads.tiles() {
            if o != Owner::Town || s.town_at(tile) != Some(t as TownId) {
                continue;
            }
            let (dx, dz) = (tile.0 as i64 - c.0 as i64, tile.1 as i64 - c.1 as i64);
            let ew = links & (Dir::E.bit() | Dir::W.bit()) != 0;
            let ns = links & (Dir::N.bit() | Dir::S.bit()) != 0;
            assert!(
                (ew && dz.rem_euclid(block) == 0)
                    || (ns && dx.rem_euclid(block) == 0)
                    || !(ew || ns),
                "{tile:?} links {links:b} is off the grid"
            );
        }
    }

    #[test]
    fn growth_is_deterministic() {
        let w = World::flat(2, 9, 1);
        let mut a = Sim::new(&w, 0);
        let mut b = a.clone();
        grow_served(&w, &mut a, 0, 30);
        grow_served(&w, &mut b, 0, 30);
        let sig = |s: &Sim| {
            let houses: Vec<_> = s
                .houses
                .iter()
                .map(|h| (h.tile, h.zone, h.tier, h.population, h.jobs))
                .collect();
            let roads: Vec<_> = s.roads.tiles().collect();
            (houses, roads)
        };
        assert_eq!(sig(&a), sig(&b));
    }

    #[test]
    fn old_saves_get_tiers_that_fit_their_residents() {
        let w = World::flat(2, 9, 1);
        let mut s = Sim::new(&w, 0);
        let big = s.lot_capacity(Zone::Residential, 1) + 10;
        s.houses[0] = House {
            population: big,
            zone: Zone::Residential,
            tier: 0,
            ..s.houses[0].clone()
        };
        s.adopt_buildings();
        assert_eq!(s.houses[0].tier, 2);
        assert_eq!(s.houses[0].population, big, "nobody is evicted");
        // An older save's houses have no zone, tier or jobs.
        let json = r#"{"tile":[3,4],"town":0,"population":30,"style":9}"#;
        let h: House = serde_json::from_str(json).unwrap();
        assert_eq!((h.zone, h.tier, h.jobs), (Zone::Residential, 0, 0));
    }
}
