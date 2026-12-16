//! Town authorities: every town's council keeps a rating of every company,
//! and acts on it.
//!
//! The rating (0 to 1000, starting at 500) rises with good service in the town
//! (served stops with good ratings, passengers carried) and falls with
//! construction noise (new road, stops, rail inside town limits), demolition
//! and stops left unserved. It drifts slowly back towards neutral.
//!
//! Effects: below `PERMIT_DEMOLISH` the council refuses the company
//! demolition, below `PERMIT_BUILD` any construction inside town limits;
//! below `FINE_FREE` demolition is fined; crossing a permit line makes the
//! news. Rivals are rated by the same rules as the player.
//!
//! Builders ask `Sim::authority_check(company, tile, Permit)` before building
//! and tell the council with `Sim::authority_record(company, tile, Act)` after.
//! Commands do both through `command_permit` / `command_acts` in `command.rs`;
//! a new builder (rail) calls them from its own quote and apply.

use super::Sim;
use super::command::{Command, Refusal};
use super::company::CompanyId;
use super::economy::{Money, Price};
use super::news::NewsKind;
use super::roads::Tile;
use super::stations::StationId;
use super::towns::{House, TownId};
use serde::{Deserialize, Serialize};

/// A council's rating of a company.
pub type Rating = i16;
pub const RATING_MIN: Rating = 0;
pub const RATING_MAX: Rating = 1000;
/// Every company starts here in every town.
pub const RATING_START: Rating = 500;
/// Below this the council refuses the company any construction in town.
pub const PERMIT_BUILD: Rating = 250;
/// Below this the council refuses the company demolition in town.
pub const PERMIT_DEMOLISH: Rating = 400;
/// At or above this demolition is not fined.
pub const FINE_FREE: Rating = 700;

/// Points per new road tile inside town limits (construction noise).
pub const ROAD_TILE_POINTS: Rating = -2;
/// Points per new stop.
pub const STOP_POINTS: Rating = -4;
/// Points per new rail tile.
pub const RAIL_TILE_POINTS: Rating = -4;
/// Points lost for demolishing a building: a base plus one per this many
/// people who lived or worked there, up to `DEMOLISH_MAX`.
pub const DEMOLISH_POINTS: Rating = 60;
pub const DEMOLISH_PEOPLE_PER_POINT: u32 = 4;
pub const DEMOLISH_MAX: Rating = 250;
/// Monthly: a stop nobody calls at for this many days counts as abandoned
/// and costs points each month after.
pub const ABANDONED_DAYS: u64 = 60;
pub const ABANDONED_POINTS: Rating = -20;
/// Monthly: a served stop earns (its rating - this) / 5 points.
pub const SERVED_STOP_PAR: i32 = 50;
/// Monthly: a point per this many passengers boarded in town.
pub const RIDERS_PER_POINT: u32 = 40;
/// Monthly cap on what service earns (with forgiveness pulling back to
/// neutral, the best service settles near 740, very good).
pub const SERVICE_MAX: Rating = 20;
/// Monthly: the rating moves this fraction of the way back to neutral.
pub const FORGIVE_DIVISOR: Rating = 12;

/// What the council thinks, in words.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Attitude {
    Appalling,
    VeryPoor,
    Poor,
    Mediocre,
    Good,
    VeryGood,
    Excellent,
}

impl Attitude {
    pub fn of(r: Rating) -> Attitude {
        match r {
            ..100 => Attitude::Appalling,
            100..250 => Attitude::VeryPoor,
            250..400 => Attitude::Poor,
            400..550 => Attitude::Mediocre,
            550..700 => Attitude::Good,
            700..850 => Attitude::VeryGood,
            _ => Attitude::Excellent,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Attitude::Appalling => "APPALLING",
            Attitude::VeryPoor => "VERY POOR",
            Attitude::Poor => "POOR",
            Attitude::Mediocre => "MEDIOCRE",
            Attitude::Good => "GOOD",
            Attitude::VeryGood => "VERY GOOD",
            Attitude::Excellent => "EXCELLENT",
        }
    }
}

/// What a builder asks the council's leave for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Permit {
    /// New road, stops, rail, stations.
    Build,
    /// Knocking down a building.
    Demolish,
}

/// Something a company did in town that the council notices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// New road on this many tiles.
    BuildRoad {
        tiles: u32,
    },
    BuildStop,
    /// New rail track on this many tiles.
    BuildRail {
        tiles: u32,
    },
    /// A building knocked down, with this many residents and workers.
    Demolish {
        people: u32,
    },
}

impl Act {
    /// The rating change.
    pub fn points(self) -> Rating {
        let per = |p: Rating, n: u32| (p as i32 * n as i32).max(-(RATING_MAX as i32)) as Rating;
        match self {
            Act::BuildRoad { tiles } => per(ROAD_TILE_POINTS, tiles),
            Act::BuildStop => STOP_POINTS,
            Act::BuildRail { tiles } => per(RAIL_TILE_POINTS, tiles),
            Act::Demolish { people } => {
                let lost = DEMOLISH_POINTS as u32 + people / DEMOLISH_PEOPLE_PER_POINT;
                -(lost.min(DEMOLISH_MAX as u32) as Rating)
            }
        }
    }
}

/// Every council's ratings. Saved.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Authority {
    /// By town, then company; missing entries are `RATING_START`.
    pub ratings: Vec<Vec<Rating>>,
    /// Stops nobody calls at, and the day that was first noticed.
    pub idle_since: Vec<(StationId, u64)>,
}

impl Authority {
    pub fn get(&self, town: TownId, company: CompanyId) -> Rating {
        self.ratings
            .get(town as usize)
            .and_then(|r| r.get(company as usize))
            .copied()
            .unwrap_or(RATING_START)
    }

    fn set(&mut self, town: TownId, company: CompanyId, r: Rating) {
        let (t, c) = (town as usize, company as usize);
        if self.ratings.len() <= t {
            self.ratings.resize(t + 1, Vec::new());
        }
        let row = &mut self.ratings[t];
        if row.len() <= c {
            row.resize(c + 1, RATING_START);
        }
        row[c] = r;
    }
}

impl Sim {
    /// Town `town`'s council's rating of `company`.
    pub fn rating(&self, town: TownId, company: CompanyId) -> Rating {
        self.authority.get(town, company)
    }

    /// May `company` do `permit` on `tile`? Outside every town's limits the
    /// answer is always yes.
    pub fn authority_check(
        &self,
        company: CompanyId,
        tile: Tile,
        permit: Permit,
    ) -> Result<(), Refusal> {
        let Some(town) = self.town_at(tile) else {
            return Ok(());
        };
        let r = self.rating(town, company);
        let line = match permit {
            Permit::Build => PERMIT_BUILD,
            Permit::Demolish => PERMIT_DEMOLISH,
        };
        if r >= line {
            return Ok(());
        }
        Err(Refusal::at(
            format!(
                "{} COUNCIL REFUSES: RATING {}",
                self.towns[town as usize].name,
                Attitude::of(r).label()
            ),
            tile,
        ))
    }

    /// Tells the council of the town around `tile` (if any) what `company` did.
    pub fn authority_record(&mut self, company: CompanyId, tile: Tile, act: Act) {
        if let Some(town) = self.town_at(tile) {
            self.adjust_rating(town, company, act.points());
        }
    }

    /// Moves a rating by `delta` (clamped), with news when it crosses a
    /// permit line.
    pub(super) fn adjust_rating(&mut self, town: TownId, company: CompanyId, delta: Rating) {
        if delta == 0 || company as usize >= self.companies.len() {
            return;
        }
        let before = self.rating(town, company);
        let after = (before as i32 + delta as i32).clamp(RATING_MIN as i32, RATING_MAX as i32);
        let after = after as Rating;
        self.authority.set(town, company, after);
        let (tname, cname) = (
            self.towns[town as usize].name.clone(),
            self.company(company).name.clone(),
        );
        let crossed = |line: Rating| {
            if before >= line && after < line {
                Some(true)
            } else if before < line && after >= line {
                Some(false)
            } else {
                None
            }
        };
        let news = match (crossed(PERMIT_BUILD), crossed(PERMIT_DEMOLISH)) {
            (Some(true), _) => Some((
                NewsKind::Warning,
                format!("{tname} COUNCIL REFUSES {cname} ANY MORE BUILDING PERMITS"),
            )),
            (_, Some(true)) => Some((
                NewsKind::Warning,
                format!("{tname} COUNCIL WILL NO LONGER LET {cname} DEMOLISH"),
            )),
            (Some(false), _) => Some((
                NewsKind::Town,
                format!("{tname} COUNCIL GRANTS {cname} BUILDING PERMITS AGAIN"),
            )),
            (_, Some(false)) => Some((
                NewsKind::Town,
                format!("{tname} COUNCIL LETS {cname} DEMOLISH AGAIN"),
            )),
            _ => None,
        };
        if let Some((kind, text)) = news {
            let at = self.towns[town as usize].center;
            self.post(kind, text, Some(company), Some(at));
        }
    }

    /// The fine the council of `h`'s town charges `company` for demolishing
    /// it: none at `FINE_FREE` or better, rising to the full fine (a base per
    /// 20 people) at `PERMIT_DEMOLISH`.
    pub fn demolition_fine(&self, company: CompanyId, h: &House) -> Money {
        let r = self.rating(h.town, company);
        if r >= FINE_FREE {
            return 0;
        }
        let full = self.price(Price::DemolitionFine) * (1 + h.people() as Money / 20);
        let short = (FINE_FREE - r.max(PERMIT_DEMOLISH)) as Money;
        full * short / (FINE_FREE - PERMIT_DEMOLISH) as Money
    }

    /// The council permits a command needs (demolition is checked in its quote).
    pub(super) fn command_permit(&self, company: CompanyId, cmd: &Command) -> Result<(), Refusal> {
        match cmd {
            Command::BuildRoad { path } => path
                .iter()
                .filter(|&&t| self.size > t.0 && self.size > t.1 && !self.roads.has(t))
                .try_for_each(|&t| self.authority_check(company, t, Permit::Build)),
            Command::BuildStation { tile } | Command::BuildTruckStop { tile } => {
                self.authority_check(company, *tile, Permit::Build)
            }
            Command::BuildRailStation { runs, .. } => runs
                .iter()
                .filter(|r| self.size > r.from.0 && self.size > r.from.1)
                .try_for_each(|r| self.authority_check(company, r.from, Permit::Build)),
            Command::BuildTrack { path, .. } => path
                .iter()
                .filter(|&&t| self.size > t.0 && self.size > t.1 && !self.rail.has(t))
                .try_for_each(|&t| self.authority_check(company, t, Permit::Build)),
            Command::RemoveTrack { tiles } => tiles
                .iter()
                .filter(|&&t| self.rail.owner(t) == Some(company))
                .try_for_each(|&t| self.authority_check(company, t, Permit::Demolish)),
            _ => Ok(()),
        }
    }

    /// What a command about to be applied will tell the councils, by tile
    /// (worked out before it changes anything).
    pub(super) fn command_acts(&self, cmd: &Command) -> Vec<(Tile, Act)> {
        match cmd {
            Command::BuildRoad { path } => path
                .iter()
                .filter(|&&t| !self.roads.has(t))
                .map(|&t| (t, Act::BuildRoad { tiles: 1 }))
                .collect(),
            Command::BuildStation { tile } | Command::BuildTruckStop { tile } => {
                vec![(*tile, Act::BuildStop)]
            }
            Command::BuildRailStation {
                runs,
                station: None,
            } => runs
                .first()
                .map(|r| (r.from, Act::BuildStop))
                .into_iter()
                .collect(),
            Command::BuildTrack { path, .. } => path
                .iter()
                .filter(|&&t| !self.rail.has(t))
                .map(|&t| (t, Act::BuildRail { tiles: 1 }))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Monthly: every council reviews every company's service in its town.
    pub(super) fn authority_month(&mut self) {
        let today = self.day();
        let served = self.served_stations();
        // Stops nobody calls at: when that was first noticed.
        let mut idle: Vec<(StationId, u64)> = Vec::new();
        for s in &self.stations {
            if served.contains(&s.id) {
                continue;
            }
            let since = self
                .authority
                .idle_since
                .iter()
                .find(|(id, _)| *id == s.id)
                .map_or(today, |&(_, d)| d);
            idle.push((s.id, since));
        }
        self.authority.idle_since = idle;
        for town in 0..self.towns.len() as TownId {
            for c in 0..self.companies.len() {
                let company = c as CompanyId;
                if self.companies[c].bankrupt {
                    continue;
                }
                let mut service: i32 = 0;
                let mut penalty: i32 = 0;
                let mut boarded = 0;
                for s in self
                    .stations
                    .iter()
                    .filter(|s| s.owner == company && s.town == Some(town))
                {
                    if served.contains(&s.id) {
                        service += (s.rating as i32 - SERVED_STOP_PAR) / 5;
                        boarded += s.boarded_last_month;
                    } else if self
                        .authority
                        .idle_since
                        .iter()
                        .any(|&(id, d)| id == s.id && today.saturating_sub(d) >= ABANDONED_DAYS)
                    {
                        penalty += ABANDONED_POINTS as i32;
                    }
                }
                service += (boarded / RIDERS_PER_POINT) as i32;
                let service = service.min(SERVICE_MAX as i32);
                let r = self.rating(town, company);
                let forgive = ((RATING_START - r) / FORGIVE_DIVISOR) as i32;
                let delta = (service + penalty + forgive).clamp(-1000, 1000) as Rating;
                self.adjust_rating(town, company, delta);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::company::PLAYER;
    use crate::sim::economy::{DEMOLITION_FINE, START_MONEY};
    use crate::world::World;

    fn town_sim() -> (World, Sim) {
        let w = World::flat(1, 77, 1);
        let s = Sim::new(&w, 1);
        (w, s)
    }

    /// A free tile inside town 0's limits with free neighbours east, for a
    /// short new road.
    fn open_in_town(s: &Sim, w: &World) -> Tile {
        let c = s.towns[0].center;
        let r = s.towns[0].radius as i64;
        for dz in -r..=r {
            for dx in -r..=r {
                let t = ((c.0 as i64 + dx) as u32, (c.1 as i64 + dz) as u32);
                let e = (t.0 + 1, t.1);
                if s.town_at(t) == Some(0)
                    && s.tile_use(t).is_empty()
                    && s.tile_use(e).is_empty()
                    && s.site_free(w, t, 3.0)
                    && s.site_free(w, e, 3.0)
                {
                    return t;
                }
            }
        }
        panic!("no open tile in town");
    }

    #[test]
    fn attitudes_follow_the_rating() {
        assert_eq!(Attitude::of(RATING_START), Attitude::Mediocre);
        assert_eq!(Attitude::of(0), Attitude::Appalling);
        assert_eq!(Attitude::of(RATING_MAX), Attitude::Excellent);
        assert!(Attitude::of(PERMIT_BUILD - 1) < Attitude::of(PERMIT_DEMOLISH - 1));
    }

    #[test]
    fn demolition_lowers_the_rating_and_is_fined() {
        let (w, mut s) = town_sim();
        let h = s.houses.iter().find(|h| h.town == 0).unwrap().clone();
        let fine = s.demolition_fine(PLAYER, &h);
        assert!(fine > 0, "a mediocre rating is fined");
        assert!(fine <= DEMOLITION_FINE * (1 + h.people() as Money / 20));
        let cmd = Command::DemolishHouse { tile: h.tile };
        let cost = s.quote(&w, PLAYER, &cmd).unwrap();
        let people = h.people() as u16;
        assert_eq!(cost, s.demolish_cost(people) + fine);
        s.apply(&w, PLAYER, &cmd).unwrap();
        assert_eq!(s.company(PLAYER).money, START_MONEY - cost);
        let want = RATING_START + Act::Demolish { people: h.people() }.points();
        assert_eq!(s.rating(0, PLAYER), want);
        assert!(s.news.iter().any(|n| n.text.contains("FINES")));
        // A good rating is not fined.
        s.authority.set(0, PLAYER, FINE_FREE);
        let h2 = s.houses.iter().find(|h| h.town == 0).unwrap().clone();
        assert_eq!(s.demolition_fine(PLAYER, &h2), 0);
    }

    #[test]
    fn councils_refuse_permits_to_low_rated_companies() {
        let (w, mut s) = town_sim();
        let t = open_in_town(&s, &w);
        let road = Command::BuildRoad {
            path: vec![t, (t.0 + 1, t.1)],
        };
        assert!(s.quote(&w, PLAYER, &road).is_ok());
        // Poor: building still allowed, demolition refused.
        s.adjust_rating(0, PLAYER, PERMIT_DEMOLISH - 1 - RATING_START);
        assert!(s.news.iter().any(|n| n.text.contains("NO LONGER LET")));
        assert!(s.quote(&w, PLAYER, &road).is_ok());
        let h = s.houses.iter().find(|h| h.town == 0).unwrap().tile;
        let r = s
            .quote(&w, PLAYER, &Command::DemolishHouse { tile: h })
            .unwrap_err();
        assert!(r.reason.contains("COUNCIL REFUSES"), "{}", r.reason);
        // Very poor: no building either, but only inside town limits.
        s.adjust_rating(0, PLAYER, -200);
        assert!(s.rating(0, PLAYER) < PERMIT_BUILD);
        let r = s.quote(&w, PLAYER, &road).unwrap_err();
        assert!(r.reason.contains("COUNCIL REFUSES"), "{}", r.reason);
        assert!(s.news.iter().any(|n| n.text.contains("ANY MORE BUILDING")));
        assert!(s.authority_check(PLAYER, t, Permit::Build).is_err());
        assert!(
            s.authority_check(1, t, Permit::Build).is_ok(),
            "rivals are rated apart"
        );
        let far = (0..s.size)
            .flat_map(|z| (0..s.size).map(move |x| (x, z)))
            .find(|&t| s.town_at(t).is_none())
            .unwrap();
        assert!(s.authority_check(PLAYER, far, Permit::Build).is_ok());
    }

    #[test]
    fn construction_noise_costs_points() {
        let (w, mut s) = town_sim();
        let t = open_in_town(&s, &w);
        let road = Command::BuildRoad {
            path: vec![t, (t.0 + 1, t.1)],
        };
        s.apply(&w, PLAYER, &road).unwrap();
        assert_eq!(s.rating(0, PLAYER), RATING_START + 2 * ROAD_TILE_POINTS);
        // Rebuilding over existing road is quiet.
        s.apply(&w, PLAYER, &road).unwrap();
        assert_eq!(s.rating(0, PLAYER), RATING_START + 2 * ROAD_TILE_POINTS);
    }

    #[test]
    fn rivals_who_demolish_are_treated_like_the_player() {
        let (w, mut s) = town_sim();
        let mut twin = s.clone();
        let h = s.houses.iter().find(|h| h.town == 0).unwrap().clone();
        let cmd = Command::DemolishHouse { tile: h.tile };
        let mine = s.apply(&w, PLAYER, &cmd).unwrap();
        let theirs = twin.apply(&w, 1, &cmd).unwrap();
        assert_eq!(mine, theirs, "same price and fine");
        assert_eq!(s.rating(0, PLAYER), twin.rating(0, 1));
        assert_eq!(
            twin.rating(0, PLAYER),
            RATING_START,
            "the player is not blamed"
        );
        assert_eq!(s.company(PLAYER).opinion, twin.company(1).opinion);
        // A rival that keeps knocking houses down loses its permits.
        while twin.rating(0, 1) >= PERMIT_DEMOLISH {
            let t = twin.houses.iter().find(|h| h.town == 0).unwrap().tile;
            twin.apply(&w, 1, &Command::DemolishHouse { tile: t })
                .unwrap();
        }
        let t = twin.houses.iter().find(|h| h.town == 0).unwrap().tile;
        let r = twin.quote(&w, 1, &Command::DemolishHouse { tile: t });
        assert!(r.unwrap_err().reason.contains("COUNCIL REFUSES"));
        assert!(
            twin.quote(&w, PLAYER, &Command::DemolishHouse { tile: t })
                .is_ok()
        );
    }

    #[test]
    fn ratings_recover_and_abandoned_stops_cost() {
        let (w, mut s) = town_sim();
        s.adjust_rating(0, PLAYER, -300);
        let low = s.rating(0, PLAYER);
        s.authority_month();
        assert!(s.rating(0, PLAYER) > low, "councils forgive slowly");
        // An unserved stop in town costs points once it has stood idle.
        let t = open_in_town(&s, &w);
        let road = Command::BuildRoad {
            path: vec![t, (t.0 + 1, t.1)],
        };
        s.apply(&w, 1, &road).unwrap();
        s.apply(&w, 1, &Command::BuildStation { tile: t }).unwrap();
        let start = s.rating(0, 1);
        s.authority_month();
        let after_first = s.rating(0, 1);
        assert!(after_first >= start, "a new stop is not abandoned yet");
        s.tick += (ABANDONED_DAYS + 1) * TICKS_PER_DAY;
        s.authority_month();
        assert!(s.rating(0, 1) < after_first - 10, "abandoned stop costs");
    }
}
