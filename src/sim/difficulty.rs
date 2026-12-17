//! Difficulty: Easy, Normal or Hard. One table (`Difficulty::rules`) holds
//! every number a setting changes; the rest of the sim reads it from there.
//! Normal is the tuned baseline, so every percentage is 100 there. All
//! integers, so a game plays the same on every machine.

use super::economy::{Money, START_MONEY};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Difficulty {
    Easy,
    /// Old saves have no difficulty and load as this.
    #[default]
    Normal,
    Hard,
}

/// What a difficulty changes. Percentages scale the baseline (100 = as is).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DifficultyRules {
    pub label: &'static str,
    /// Cash each company starts with.
    pub start_cash: Money,
    /// Fares and freight pay.
    pub pay_pct: i64,
    /// Building and removing anything, buying vehicles, demolition.
    pub build_pct: i64,
    /// Running costs of vehicles.
    pub running_pct: i64,
    /// Yearly upkeep of roads, track and stops.
    pub upkeep_pct: i64,
    /// How fast served towns grow (their monthly building attempts).
    pub growth_pct: i64,
    /// Month-ends in the red, in a row, before bankruptcy.
    pub bankrupt_months: u8,
    /// Rivals sit idle for this many days after the game starts.
    pub rival_delay_days: u64,
    /// Days between a rival's turns.
    pub rival_turn_days: u64,
    /// Cash a rival keeps back, in percent of its baseline reserve.
    pub rival_reserve_pct: i64,
    /// Waiting passengers at a stop that make a rival add a bus.
    pub rival_crowded: u32,
    pub rival_max_buses: usize,
    /// Rivals a new game starts with (the new-world screen can change it).
    pub rivals: usize,
}

const RULES: [DifficultyRules; 3] = [
    DifficultyRules {
        label: "EASY",
        start_cash: START_MONEY * 5 / 3,
        pay_pct: 115,
        build_pct: 80,
        running_pct: 85,
        upkeep_pct: 70,
        growth_pct: 130,
        bankrupt_months: 6,
        rival_delay_days: 240,
        rival_turn_days: 10,
        rival_reserve_pct: 150,
        rival_crowded: 90,
        rival_max_buses: 4,
        rivals: 1,
    },
    DifficultyRules {
        label: "NORMAL",
        start_cash: START_MONEY,
        pay_pct: 100,
        build_pct: 100,
        running_pct: 100,
        upkeep_pct: 100,
        growth_pct: 100,
        bankrupt_months: 4,
        rival_delay_days: 60,
        rival_turn_days: 7,
        rival_reserve_pct: 100,
        rival_crowded: 60,
        rival_max_buses: 6,
        rivals: 2,
    },
    DifficultyRules {
        label: "HARD",
        start_cash: START_MONEY * 2 / 3,
        pay_pct: 90,
        build_pct: 115,
        running_pct: 110,
        upkeep_pct: 125,
        growth_pct: 80,
        bankrupt_months: 3,
        rival_delay_days: 0,
        rival_turn_days: 5,
        rival_reserve_pct: 60,
        rival_crowded: 45,
        rival_max_buses: 8,
        rivals: 3,
    },
];

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

    pub fn rules(self) -> &'static DifficultyRules {
        &RULES[self as usize]
    }

    pub fn label(self) -> &'static str {
        self.rules().label
    }

    /// The next one up (`dir` 1) or down (-1), stopping at the ends.
    pub fn step(self, dir: i32) -> Difficulty {
        let i = (self as i32 + dir).clamp(0, Self::ALL.len() as i32 - 1);
        Self::ALL[i as usize]
    }

    /// Parses "easy", "normal" or "hard" in any case.
    pub fn parse(s: &str) -> Option<Difficulty> {
        Self::ALL
            .into_iter()
            .find(|d| d.label().eq_ignore_ascii_case(s))
    }
}

/// `base` scaled by `pct` percent, rounded to nearest; exact at 100.
pub fn scale(base: Money, pct: i64) -> Money {
    (base * pct + 50).div_euclid(100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Sim;
    use crate::sim::economy::{BUS_PRICE, BUS_RUNNING, Price, STATION_UPKEEP};
    use crate::sim::vehicles::{Carries, VehicleKind};
    use crate::world::World;

    fn sim(d: Difficulty) -> (Sim, World) {
        let w = World::flat(1, 1, 0);
        (Sim::new_with(&w, 2, d), w)
    }

    #[test]
    fn normal_is_the_baseline() {
        let r = Difficulty::Normal.rules();
        for pct in [
            r.pay_pct,
            r.build_pct,
            r.running_pct,
            r.upkeep_pct,
            r.growth_pct,
        ] {
            assert_eq!(pct, 100);
        }
        assert_eq!(r.start_cash, START_MONEY);
        assert_eq!(Difficulty::default(), Difficulty::Normal);
        let (s, _) = sim(Difficulty::Normal);
        assert_eq!(s.price(Price::Vehicle(VehicleKind::Bus)), BUS_PRICE);
    }

    #[test]
    fn settings_run_from_easy_to_hard() {
        let [e, n, h] = Difficulty::ALL.map(|d| *d.rules());
        assert!(e.start_cash > n.start_cash && n.start_cash > h.start_cash);
        assert!(e.pay_pct > n.pay_pct && n.pay_pct > h.pay_pct);
        assert!(e.build_pct < n.build_pct && n.build_pct < h.build_pct);
        assert!(e.running_pct < n.running_pct && n.running_pct < h.running_pct);
        assert!(e.upkeep_pct < n.upkeep_pct && n.upkeep_pct < h.upkeep_pct);
        assert!(e.growth_pct > n.growth_pct && n.growth_pct > h.growth_pct);
        assert!(e.bankrupt_months > n.bankrupt_months && n.bankrupt_months > h.bankrupt_months);
        assert!(e.rival_delay_days > n.rival_delay_days);
        assert!(n.rival_delay_days > h.rival_delay_days);
        assert!(e.rival_turn_days > n.rival_turn_days && n.rival_turn_days > h.rival_turn_days);
        assert!(e.rival_reserve_pct > n.rival_reserve_pct);
        assert!(n.rival_reserve_pct > h.rival_reserve_pct);
        assert!(e.rival_crowded > n.rival_crowded && n.rival_crowded > h.rival_crowded);
        assert!(e.rival_max_buses < n.rival_max_buses && n.rival_max_buses < h.rival_max_buses);
        assert!(e.rivals < n.rivals && n.rivals < h.rivals);
        assert_eq!(Difficulty::Easy.step(-1), Difficulty::Easy);
        assert_eq!(Difficulty::Easy.step(1), Difficulty::Normal);
        assert_eq!(Difficulty::Hard.step(1), Difficulty::Hard);
        assert_eq!(Difficulty::parse("hArD"), Some(Difficulty::Hard));
        assert_eq!(Difficulty::parse("insane"), None);
    }

    #[test]
    fn costs_pay_and_cash_follow_the_difficulty() {
        let (e, _) = sim(Difficulty::Easy);
        let (n, _) = sim(Difficulty::Normal);
        let (h, _) = sim(Difficulty::Hard);
        let bus = Price::Vehicle(VehicleKind::Bus);
        assert_eq!(e.price(bus), BUS_PRICE * 80 / 100);
        assert_eq!(h.price(bus), BUS_PRICE * 115 / 100);
        let run = Price::Running(VehicleKind::Bus);
        assert_eq!(e.price(run), BUS_RUNNING * 85 / 100);
        assert_eq!(h.price(run), BUS_RUNNING * 110 / 100);
        assert_eq!(e.price(Price::StopUpkeep), STATION_UPKEEP * 70 / 100);
        assert_eq!(h.price(Price::StopUpkeep), STATION_UPKEEP * 125 / 100);
        assert!(e.price(Price::RoadTile) < n.price(Price::RoadTile));
        assert!(h.price(Price::RoadTile) > n.price(Price::RoadTile));
        let fare = |s: &Sim| s.delivery_pay(Carries::Passengers, 4800, 0);
        assert!(fare(&e) > fare(&n) && fare(&n) > fare(&h));
        assert_eq!(e.company(0).money, Difficulty::Easy.rules().start_cash);
        assert_eq!(h.company(1).money, Difficulty::Hard.rules().start_cash);
        assert_eq!(n.company(2).money, START_MONEY);
    }

    #[test]
    fn rivals_wait_out_their_delay() {
        let w = World::generate_with_id(1, 0xC0FFEE, 2, 1);
        let mut sim = Sim::new_with(&w, 1, Difficulty::Easy);
        for _ in 0..200 * crate::sim::TICKS_PER_DAY {
            sim.step(&w);
        }
        assert!(sim.stations.is_empty(), "easy rivals start late");
        let mut hard = Sim::new_with(&w, 1, Difficulty::Hard);
        for _ in 0..60 * crate::sim::TICKS_PER_DAY {
            hard.step(&w);
        }
        assert!(!hard.stations.is_empty(), "hard rivals start at once");
    }

    #[test]
    fn bankruptcy_tolerance_follows_the_difficulty() {
        for d in Difficulty::ALL {
            let w = World::flat(1, 1, 0);
            let mut sim = Sim::new_with(&w, 1, d);
            sim.company_mut(1).money = -5;
            let months = d.rules().bankrupt_months as u64;
            for _ in 0..(months * 28 - 20) * crate::sim::TICKS_PER_DAY {
                sim.step(&w);
            }
            assert!(!sim.company(1).bankrupt, "{d:?} too early");
            for _ in 0..(months * 4 + 25) * crate::sim::TICKS_PER_DAY {
                sim.step(&w);
            }
            assert!(sim.company(1).bankrupt, "{d:?} too late");
        }
    }

    #[test]
    fn served_towns_grow_faster_on_easy() {
        let grow = |d| {
            let w = World::generate_with_id(1, 7, 1, 1);
            let mut s = Sim::new_with(&w, 0, d);
            for _ in 0..12 {
                for t in &mut s.towns {
                    t.boarded_last_month = t.population / 3;
                }
                s.grow_towns(&w);
            }
            s.towns.iter().map(|t| t.population).sum::<u32>()
        };
        assert!(grow(Difficulty::Easy) > grow(Difficulty::Hard));
    }

    #[test]
    fn old_saves_load_as_normal() {
        let (s, _) = sim(Difficulty::Hard);
        let mut v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["difficulty"], "Hard");
        v.as_object_mut().unwrap().remove("difficulty");
        let old: Sim = serde_json::from_value(v).unwrap();
        assert_eq!(old.difficulty, Difficulty::Normal);
        assert_eq!(scale(1234, 100), 1234);
    }
}
