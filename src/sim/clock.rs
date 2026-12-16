//! Turns real time into whole simulation ticks. Rendering runs at any frame
//! rate; the simulation only ever moves in fixed ticks, and `alpha` says how far
//! the present moment is between the last tick and the next (for interpolation).

use super::TICKS_PER_DAY;

/// Game days per real second at each speed step; step 0 is paused.
pub const SPEEDS: [u32; 5] = [0, 1, 2, 4, 8];
/// At most this many ticks per frame, so a long stall can't freeze the game catching up.
const MAX_TICKS_PER_FRAME: u32 = 8 * TICKS_PER_DAY as u32;

#[derive(Clone, Debug)]
pub struct Clock {
    /// Index into `SPEEDS`.
    pub speed: usize,
    /// The speed to go back to when unpausing.
    resume: usize,
    /// Fraction of a tick carried over between frames.
    carry: f32,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            speed: 1,
            resume: 1,
            carry: 0.0,
        }
    }
}

impl Clock {
    pub fn paused(&self) -> bool {
        self.speed == 0
    }

    /// Days per second at the current speed (0 when paused).
    pub fn days_per_second(&self) -> u32 {
        SPEEDS[self.speed]
    }

    pub fn toggle_pause(&mut self) {
        if self.paused() {
            self.speed = self.resume;
        } else {
            self.resume = self.speed;
            self.speed = 0;
        }
    }

    pub fn set_speed(&mut self, speed: usize) {
        self.speed = speed.min(SPEEDS.len() - 1);
        if self.speed > 0 {
            self.resume = self.speed;
        }
    }

    /// One step faster (from paused, resumes at 1x).
    pub fn faster(&mut self) {
        self.set_speed(self.speed + 1);
    }

    /// One step slower, down to 1x; pausing is Space's job.
    pub fn slower(&mut self) {
        if self.speed > 1 {
            self.set_speed(self.speed - 1);
        }
    }

    /// How many ticks to run for a frame of `dt` real seconds.
    pub fn advance(&mut self, dt: f32) -> u32 {
        if self.paused() {
            return 0;
        }
        self.carry += dt * self.days_per_second() as f32 * TICKS_PER_DAY as f32;
        let whole = self.carry.floor();
        self.carry -= whole;
        (whole as u32).min(MAX_TICKS_PER_FRAME)
    }

    /// Progress (0..1) from the last tick towards the next.
    pub fn alpha(&self) -> f32 {
        if self.paused() { 1.0 } else { self.carry }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_second_at_1x_is_one_day_of_ticks() {
        let mut c = Clock::default();
        let ticks: u32 = (0..60).map(|_| c.advance(1.0 / 60.0)).sum();
        assert!((ticks as i64 - TICKS_PER_DAY as i64).abs() <= 1, "{ticks}");
        c.set_speed(4); // 8x
        let ticks: u32 = (0..60).map(|_| c.advance(1.0 / 60.0)).sum();
        assert!((ticks as i64 - 8 * TICKS_PER_DAY as i64).abs() <= 1);
    }

    #[test]
    fn pause_resumes_at_the_previous_speed() {
        let mut c = Clock::default();
        c.faster();
        c.faster(); // 4x
        c.toggle_pause();
        assert_eq!(c.advance(1.0), 0);
        c.toggle_pause();
        assert_eq!(c.days_per_second(), 4);
        c.slower();
        c.slower();
        c.slower();
        assert_eq!(c.days_per_second(), 1, "slower stops at 1x");
    }

    #[test]
    fn a_long_stall_is_capped() {
        let mut c = Clock::default();
        assert_eq!(c.advance(30.0), MAX_TICKS_PER_FRAME);
    }
}
