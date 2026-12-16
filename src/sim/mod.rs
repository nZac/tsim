//! The simulation: everything that happens in a world, advanced in fixed ticks.
//!
//! Nothing here knows about windows, the GPU or the UI. `Sim::step` moves the
//! world forward by exactly one tick, and the same state plus the same commands
//! always gives the same result.

pub mod calendar;
pub mod clock;
pub mod command;
pub mod company;
pub mod economy;
pub mod roads;

pub use calendar::Date;
use company::{Category, Company, CompanyId};
use roads::Roads;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::world::World;

static VERSIONS: AtomicU64 = AtomicU64::new(1);

/// A number never handed out before, so renderers can tell any two states apart.
fn next_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

/// One tick is one game hour.
pub const TICKS_PER_DAY: u64 = 24;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sim {
    /// Ticks since the game began.
    pub tick: u64,
    /// Tiles per side (the world's size).
    pub size: u32,
    /// The player first, then rivals.
    pub companies: Vec<Company>,
    pub roads: Roads,
    /// Changes whenever anything that is drawn as a structure (roads, buildings,
    /// stops) changes. Not saved: every state gets a fresh number.
    #[serde(skip, default = "next_version")]
    pub version: u64,
}

impl Sim {
    /// A new game: the player's company plus `rivals` AI companies.
    pub fn new(world: &World, rivals: usize) -> Self {
        let companies = (0..=rivals)
            .map(|i| Company::new(i as CompanyId, i > 0))
            .collect();
        Self {
            tick: 0,
            size: world.size,
            companies,
            roads: Roads::new(world.size),
            version: next_version(),
        }
    }

    /// Marks the structures as changed.
    pub fn changed(&mut self) {
        self.version = next_version();
    }

    /// Whole days since the game began.
    pub fn day(&self) -> u64 {
        self.tick / TICKS_PER_DAY
    }

    pub fn date(&self) -> Date {
        Date::from_day(self.day())
    }

    pub fn company(&self, id: CompanyId) -> &Company {
        &self.companies[id as usize]
    }

    pub fn company_mut(&mut self, id: CompanyId) -> &mut Company {
        &mut self.companies[id as usize]
    }

    /// Advances the world by one tick.
    pub fn step(&mut self) {
        self.tick += 1;
        if self.tick.is_multiple_of(TICKS_PER_DAY) {
            self.new_day();
        }
    }

    fn new_day(&mut self) {
        let date = self.date();
        if date.day == 1 {
            self.end_month();
            if date.month == 1 {
                self.end_year();
            }
        }
    }

    fn end_month(&mut self) {
        for i in 0..self.companies.len() {
            let roads = self.roads.count_owned(i as CompanyId) as i64;
            let upkeep = roads * economy::ROAD_UPKEEP / 12;
            if upkeep > 0 {
                self.companies[i].book(Category::Property, -upkeep);
            }
        }
        for c in &mut self.companies {
            c.ledger.end_month();
        }
    }

    fn end_year(&mut self) {
        for c in &mut self.companies {
            c.ledger.end_year();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_and_year_ends_roll_the_books() {
        let mut sim = Sim::new(&World::flat(1, 1, 0), 1);
        assert_eq!(sim.companies.len(), 2);
        assert!(!sim.companies[0].ai && sim.companies[1].ai);
        sim.company_mut(0)
            .book(company::Category::Construction, -1000);
        for _ in 0..31 * TICKS_PER_DAY {
            sim.step();
        }
        assert_eq!(sim.date().month, 2);
        assert_eq!(sim.company(0).ledger.months, vec![-1000]);
        for _ in 0..334 * TICKS_PER_DAY {
            sim.step();
        }
        assert_eq!(sim.date().year, 1951);
        assert_eq!(sim.company(0).ledger.last_year[3], -1000);
    }
}
