//! The simulation: everything that happens in a world, advanced in fixed ticks.
//!
//! Nothing here knows about windows, the GPU or the UI. `Sim::step` moves the
//! world forward by exactly one tick, and the same state plus the same commands
//! always gives the same result.

pub mod calendar;
pub mod clock;

pub use calendar::Date;

/// One tick is one game hour.
pub const TICKS_PER_DAY: u64 = 24;

#[derive(Clone, Debug, Default)]
pub struct Sim {
    /// Ticks since the game began.
    pub tick: u64,
}

impl Sim {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whole days since the game began.
    pub fn day(&self) -> u64 {
        self.tick / TICKS_PER_DAY
    }

    pub fn date(&self) -> Date {
        Date::from_day(self.day())
    }

    /// Advances the world by one tick.
    pub fn step(&mut self) {
        self.tick += 1;
    }
}
