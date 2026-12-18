//! Companies and their books.

use super::economy::{Money, START_MONEY};
use serde::{Deserialize, Serialize};

pub type CompanyId = u8;
/// The human player's company is always the first.
pub const PLAYER: CompanyId = 0;

/// Where money comes from or goes to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Category {
    /// Fares.
    Income,
    /// Running vehicles.
    Running,
    /// Upkeep of roads and stops.
    Property,
    /// Building and removing roads and stops.
    Construction,
    /// Buying and selling vehicles.
    Vehicles,
}

impl Category {
    pub const COUNT: usize = 5;
    pub const ALL: [Category; Category::COUNT] = [
        Category::Income,
        Category::Running,
        Category::Property,
        Category::Construction,
        Category::Vehicles,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Income => "PASSENGER INCOME",
            Category::Running => "VEHICLE RUNNING",
            Category::Property => "PROPERTY UPKEEP",
            Category::Construction => "CONSTRUCTION",
            Category::Vehicles => "NEW VEHICLES",
        }
    }
}

/// Money in and out by category, for this year and the last; plus net profit
/// for each of the most recent months.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ledger {
    /// By `Category as usize`. Saves with fewer categories load padded.
    #[serde(deserialize_with = "super::compat::pad")]
    pub this_year: [Money; Category::COUNT],
    #[serde(deserialize_with = "super::compat::pad")]
    pub last_year: [Money; Category::COUNT],
    /// Net change this month so far.
    pub this_month: Money,
    /// Net change of past months, oldest first (at most `HISTORY_MONTHS`).
    pub months: Vec<Money>,
}

pub const HISTORY_MONTHS: usize = 24;

impl Ledger {
    fn record(&mut self, cat: Category, amount: Money) {
        self.this_year[cat as usize] += amount;
        self.this_month += amount;
    }

    pub fn year_total(&self, last: bool) -> Money {
        if last {
            self.last_year.iter().sum()
        } else {
            self.this_year.iter().sum()
        }
    }

    pub fn end_month(&mut self) {
        self.months.push(self.this_month);
        if self.months.len() > HISTORY_MONTHS {
            self.months.remove(0);
        }
        self.this_month = 0;
    }

    pub fn end_year(&mut self) {
        self.last_year = self.this_year;
        self.this_year = [0; Category::COUNT];
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Company {
    pub id: CompanyId,
    pub name: String,
    /// 0xRRGGBB, used for its stops, buses and roads' markings.
    pub color: u32,
    pub money: Money,
    pub ledger: Ledger,
    /// Played by the built-in rival AI.
    pub ai: bool,
    /// Consecutive month-ends spent in the red.
    pub red_months: u8,
    pub bankrupt: bool,
    /// Played by an outside agent (over the agent protocol), not the built-in AI.
    #[serde(default)]
    pub agent: bool,
    /// Built-in AI: town pairs it has already tried to link.
    #[serde(default)]
    pub tried: Vec<(u16, u16)>,
    /// What the public thinks of it, 0 to 100; low opinion loses riders.
    #[serde(default = "start_opinion")]
    pub opinion: u8,
    /// The make it buys next, per `VehicleKind` (0 is the standard).
    #[serde(default)]
    pub models: [u8; 4],
}

fn start_opinion() -> u8 {
    super::economy::OPINION_START
}

/// Names and colours handed out in order: the player first, then rivals.
pub const COMPANY_STYLES: [(&str, u32); 4] = [
    ("PLAYER TRANSIT", 0x3D8BFD),
    ("REDLINE COACHES", 0xE5484D),
    ("GREENWAY BUS CO", 0x30A46C),
    ("VIOLET MOTOR LINES", 0x8E4EC6),
];

impl Company {
    pub fn new(id: CompanyId, ai: bool) -> Self {
        let (name, color) = COMPANY_STYLES[id as usize % COMPANY_STYLES.len()];
        Self {
            id,
            name: name.to_string(),
            color,
            money: START_MONEY,
            ledger: Ledger::default(),
            ai,
            red_months: 0,
            bankrupt: false,
            agent: false,
            tried: Vec::new(),
            opinion: start_opinion(),
            models: [0; 4],
        }
    }

    /// The make of `kind` it buys next.
    pub fn model(&self, kind: super::vehicles::VehicleKind) -> u8 {
        self.models[kind as usize]
    }

    /// Adds `amount` (negative to spend) and books it.
    pub fn book(&mut self, cat: Category, amount: Money) {
        self.money += amount;
        self.ledger.record(cat, amount);
    }

    pub fn can_afford(&self, cost: Money) -> bool {
        !self.bankrupt && self.money >= cost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn books_roll_over_by_month_and_year() {
        let mut c = Company::new(PLAYER, false);
        c.book(Category::Construction, -600);
        c.book(Category::Income, 100);
        assert_eq!(c.money, START_MONEY - 500);
        assert_eq!(c.ledger.year_total(false), -500);
        c.ledger.end_month();
        assert_eq!(c.ledger.months, vec![-500]);
        c.ledger.end_year();
        assert_eq!(c.ledger.year_total(true), -500);
        assert_eq!(c.ledger.year_total(false), 0);
        for _ in 0..30 {
            c.ledger.end_month();
        }
        assert_eq!(c.ledger.months.len(), HISTORY_MONTHS);
    }

    #[test]
    fn ledgers_from_saves_with_fewer_categories_load() {
        let json = r#"{"this_year":[1,2,3],"last_year":[4],"this_month":0,"months":[]}"#;
        let l: Ledger = serde_json::from_str(json).unwrap();
        assert_eq!(l.this_year[..3], [1, 2, 3]);
        assert_eq!(l.last_year[0], 4);
        assert!(l.this_year[3..].iter().all(|&m| m == 0));
    }
}
