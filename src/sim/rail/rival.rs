//! How a built-in rival lays a heavy-rail link: two terminal stations, each
//! with two platforms so trains don't wait for each other, joined by planned
//! track, and a train. Everything goes through the same `Command`s the player
//! uses, so the rival pays, needs the councils' permits and can only build on
//! land no other company holds.
//!
//! A terminal, seen from its entry tile (`u` along the line away from the
//! other end, `v` across it):
//!
//! ```text
//! v0  entry --- 1 --- 2 === platform A === stub
//!                \
//! v1              `-- 2 === platform B === stub
//! ```
//!
//! Tile 1 of row 0 is a switch (straight on, or a 45 degree diagonal to row
//! 1). Both platforms end in a dead-end stub; trains reverse there.

use super::build::MAX_GRADE;
use super::{Dir8, grade, links_valid};
use crate::sim::Sim;
use crate::sim::command::Command;
use crate::sim::company::CompanyId;
use crate::sim::economy::{Money, Price};
use crate::sim::grid::Tile;
use crate::sim::industry::{Cargo, IndustryId};
use crate::sim::rail::{CarKind, TrackKind};
use crate::sim::routes::RouteSpec;
use crate::sim::stations::{PlatformSpec, StationId, StationKind};
use crate::sim::towns::TownId;
use crate::world::World;

/// One end of a rail link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::sim) enum Endpoint {
    Town(TownId),
    Industry(IndustryId),
}

/// What the train carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::sim) enum Haul {
    Passengers,
    Freight(Cargo),
}

impl Haul {
    pub(in crate::sim) fn cars(self) -> Vec<CarKind> {
        match self {
            Haul::Passengers => vec![CarKind::Coach; 2],
            Haul::Freight(c) => vec![CarKind::Wagon(c); 3],
        }
    }
}

/// How many sites per end, and pairs of them, are tried before giving up.
const SITES_PER_END: usize = 5;
const COMBOS: usize = 10;
/// People a passenger terminal must cover.
const MIN_PEOPLE: u32 = 40;

/// A terminal laid out on the ground.
#[derive(Clone, Debug)]
struct Site {
    score: i64,
    /// Where the main line joins.
    entry: Tile,
    /// `Dir8::E` or `Dir8::W`: the way from the entry into the terminal.
    inward: Dir8,
    /// Tiles of the two track runs (row 0 from the entry; row 1 from the switch).
    row0: Vec<Tile>,
    row1: Vec<Tile>,
    platforms: [PlatformSpec; 2],
}

impl Site {
    /// Every tile it uses except the entry.
    fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        self.row0.iter().skip(1).chain(&self.row1).copied()
    }
}

impl Sim {
    /// Where an endpoint is, and how far from it a terminal may stand (tiles).
    fn endpoint_spot(&self, e: Endpoint) -> Option<(Tile, i64)> {
        let reach = self.catchment_reach();
        match e {
            Endpoint::Town(t) => {
                let t = self.towns.get(t as usize)?;
                Some((t.center, t.radius as i64 + 2))
            }
            Endpoint::Industry(i) => {
                let i = self.industry(i)?;
                let c = i.center();
                Some(((c[0] as u32, c[1] as u32), i.size() as i64 / 2 + reach))
            }
        }
    }

    /// Platform length in tiles for a train of `cars`.
    fn rival_platform_tiles(&self, cars: &[CarKind]) -> u32 {
        let m = super::train::Train::new(cars).length_m();
        (self.scale.tiles(m).ceil() as u32 + 1).max(3)
    }

    /// Whether `t` is open ground the company can lay track on.
    fn rival_clear(&self, world: &World, me: CompanyId, t: Tile) -> bool {
        self.tile_use(t).is_empty()
            && !self.roads.has(t)
            && !self.rail.has(t)
            && self.track_tile_cost(world, me, t).is_ok()
    }

    /// The terminal with its entry at `entry`, running `s` (+1 east, -1 west)
    /// for `len` platform tiles, if the ground is open; scored by what it
    /// would serve.
    fn rival_site(
        &self,
        world: &World,
        me: CompanyId,
        end: Endpoint,
        entry: (i64, i64),
        s: i64,
        len: u32,
    ) -> Option<Site> {
        let tile = |u: i64, v: i64| -> Option<Tile> {
            let (x, z) = (entry.0 + s * u, entry.1 + v);
            (x >= 1 && z >= 1 && x < self.size as i64 - 1 && z < self.size as i64 - 1)
                .then_some((x as u32, z as u32))
        };
        let last = 3 + len as i64;
        let row0: Vec<Tile> = (0..=last).map(|u| tile(u, 0)).collect::<Option<_>>()?;
        let mut row1: Vec<Tile> = vec![row0[1]];
        for u in 2..=last {
            row1.push(tile(u, 1)?);
        }
        // Row 1 starts at the switch tile (already row 0's); the rest must be open.
        if !row0
            .iter()
            .chain(row1.iter().skip(1))
            .all(|&t| self.rival_clear(world, me, t))
        {
            return None;
        }
        let level = |row: &[Tile]| {
            row.windows(2).all(|w| {
                Dir8::between(w[0], w[1]).is_some_and(|d| grade(world, w[0], d) <= MAX_GRADE / 2.0)
            })
        };
        if !level(&row0) || !level(&row1) {
            return None;
        }
        // Platforms run from tile 3 to just short of the stub; row 1 is
        // indexed from the switch, so its tile for `u` is `u - 1`.
        let last = last as usize;
        let p0 = PlatformSpec {
            from: row0[3],
            to: row0[last - 1],
        };
        let p1 = PlatformSpec {
            from: row1[2],
            to: row1[last - 2],
        };
        let reach = self.catchment_reach();
        let (x0, x1) = (
            p0.from.0.min(p0.to.0) as i64 - reach,
            p0.from.0.max(p0.to.0) as i64 + reach,
        );
        let (z0, z1) = (p0.from.1 as i64 - reach, p0.from.1 as i64 + 1 + reach);
        let score = match end {
            Endpoint::Town(_) => {
                let people: u32 = self
                    .houses
                    .iter()
                    .filter(|h| {
                        (x0..=x1).contains(&(h.tile.0 as i64))
                            && (z0..=z1).contains(&(h.tile.1 as i64))
                    })
                    .map(|h| h.people())
                    .sum();
                if people < MIN_PEOPLE {
                    return None;
                }
                people as i64
            }
            Endpoint::Industry(i) => {
                let ind = self.industry(i)?;
                if !row0.iter().any(|&t| ind.near(t, reach)) {
                    return None;
                }
                let c = ind.center();
                let d = (c[0] - row0[3].0 as f32).abs() + (c[1] - row0[3].1 as f32).abs();
                10_000 - d as i64
            }
        };
        Some(Site {
            score,
            entry: row0[0],
            inward: if s > 0 { Dir8::E } else { Dir8::W },
            row0,
            row1,
            platforms: [p0, p1],
        })
    }

    /// The best few terminal sites near an endpoint, facing `toward`.
    fn rival_sites(
        &self,
        world: &World,
        me: CompanyId,
        end: Endpoint,
        toward: Tile,
        len: u32,
    ) -> Vec<Site> {
        let Some((c, r)) = self.endpoint_spot(end) else {
            return Vec::new();
        };
        // The fan opens towards the other end so the main line leaves cleanly.
        let s = if toward.0 >= c.0 { -1 } else { 1 };
        let span = r + len as i64 / 2 + 4;
        let mut sites = Vec::new();
        for dz in (-span..=span).step_by(2) {
            for dx in (-span..=span).step_by(2) {
                let entry = (c.0 as i64 + dx, c.1 as i64 + dz);
                if let Some(site) = self.rival_site(world, me, end, entry, s, len) {
                    sites.push(site);
                }
            }
        }
        sites.sort_by(|a, b| b.score.cmp(&a.score).then(a.entry.cmp(&b.entry)));
        sites.truncate(SITES_PER_END);
        sites
    }

    /// Builds a terminal pair, the line between them and one train, for `me`.
    /// Returns whether a working route now exists. Nothing is built unless
    /// the whole plan quotes affordable (money is `reserve` short of broke).
    pub(in crate::sim) fn rival_build_rail(
        &mut self,
        world: &World,
        me: CompanyId,
        ends: (Endpoint, Endpoint),
        haul: Haul,
        reserve: Money,
    ) -> bool {
        let cars = haul.cars();
        let len = self.rival_platform_tiles(&cars);
        let (Some((ca, _)), Some((cb, _))) =
            (self.endpoint_spot(ends.0), self.endpoint_spot(ends.1))
        else {
            return false;
        };
        let sa = self.rival_sites(world, me, ends.0, cb, len);
        let sb = self.rival_sites(world, me, ends.1, ca, len);
        let mut tried = 0;
        for a in &sa {
            for b in &sb {
                if tried >= COMBOS {
                    return false;
                }
                tried += 1;
                if let Some(plan) = self.rival_plan(world, me, a, b, &cars, reserve) {
                    return self.rival_execute(world, me, plan, &cars);
                }
            }
        }
        false
    }

    /// The commands for one pair of sites, if the line between them can be
    /// laid and paid for. The line itself is planned again once the
    /// terminals stand (see `rival_execute`), so its quote is a first guess.
    fn rival_plan(
        &self,
        world: &World,
        me: CompanyId,
        a: &Site,
        b: &Site,
        cars: &[CarKind],
        reserve: Money,
    ) -> Option<Plan> {
        let main = self.plan_track(world, me, a.entry, b.entry)?;
        if main.len() < 4 {
            return None;
        }
        // The line must not cut through a terminal, and must leave each entry
        // at an angle that fits the terminal's own link, or planning it again
        // after the terminals stand would fail.
        let blocked: Vec<Tile> = a.tiles().chain(b.tiles()).collect();
        if main.iter().any(|t| blocked.contains(t)) {
            return None;
        }
        let fits = |from: Tile, next: Tile, site: &Site| {
            Dir8::between(from, next).is_some_and(|d| links_valid(d.bit() | site.inward.bit()))
        };
        if !fits(main[0], main[1], a) || !fits(main[main.len() - 1], main[main.len() - 2], b) {
            return None;
        }
        let mut cost = self.quote(world, me, &track_cmd(main)).ok()?;
        let mut tracks = Vec::new();
        for s in [a, b] {
            tracks.push(track_cmd(s.row0.clone()));
            tracks.push(track_cmd(s.row1.clone()));
        }
        for c in &tracks {
            cost += self.quote(world, me, c).ok()?;
        }
        // Stations can't be quoted before their track exists: a generous guess.
        cost += 4 * self.price(Price::Stop(StationKind::Rail));
        cost += self.train_price(cars);
        if self.company(me).money < cost + cost / 4 + reserve {
            return None;
        }
        Some(Plan {
            tracks,
            entries: (a.entry, b.entry),
            blocked,
            stations: [a.platforms, b.platforms],
        })
    }

    fn rival_execute(
        &mut self,
        world: &World,
        me: CompanyId,
        plan: Plan,
        cars: &[CarKind],
    ) -> bool {
        // Terminals first, so the line is planned against their real links
        // and joins them at a fitting angle.
        for t in &plan.tracks {
            if self.apply(world, me, t).is_err() {
                return false;
            }
        }
        let Some(main) = self.plan_track(world, me, plan.entries.0, plan.entries.1) else {
            return false;
        };
        if main.iter().any(|t| plan.blocked.contains(t))
            || self.apply(world, me, &track_cmd(main)).is_err()
        {
            return false;
        }
        let mut ids: Vec<StationId> = Vec::new();
        for runs in plan.stations {
            let before = self.next_station_id;
            let cmd = Command::BuildRailStation {
                runs: runs.to_vec(),
                station: None,
            };
            if self.apply(world, me, &cmd).is_err() {
                return false;
            }
            ids.push(before);
        }
        self.apply(
            world,
            me,
            &Command::BuyTrain {
                route: RouteSpec::Stops(ids),
                cars: cars.to_vec(),
            },
        )
        .is_ok()
    }
}

fn track_cmd(path: Vec<Tile>) -> Command {
    Command::BuildTrack {
        path,
        kind: TrackKind::Heavy,
    }
}

struct Plan {
    /// Both terminals' track.
    tracks: Vec<Command>,
    entries: (Tile, Tile),
    blocked: Vec<Tile>,
    stations: [[PlatformSpec; 2]; 2],
}
