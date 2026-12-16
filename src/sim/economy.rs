//! Prices and rates. Every number that balances the game lives here so it can be
//! tuned in one place. Money is whole dollars.
//!
//! The constants are base (1950) values. What a company pays goes through the
//! `Prices` table on `Sim` (`Sim::price`, `Sim::delivery_pay`), which applies
//! the inflation index; sim code never reads a price constant directly.

use crate::sim::industry::Cargo;
use crate::sim::stations::StationKind;
use crate::sim::vehicles::{Carries, VehicleKind};
use serde::{Deserialize, Serialize};

pub type Money = i64;

/// Cash every company starts with.
pub const START_MONEY: Money = 1_000_000;

/// Building a road on a level tile.
pub const ROAD_TILE: Money = 600;
/// Extra per unit of height difference across the tile.
pub const ROAD_SLOPE: Money = 400;
/// Steepest tile a road can be built on (height difference across its corners).
pub const ROAD_MAX_SLOPE: f32 = 3.0;
/// Removing a road tile.
pub const ROAD_REMOVE: Money = 150;
/// Yearly upkeep per road tile, charged monthly.
pub const ROAD_UPKEEP: Money = 25;

/// Building a bus stop.
pub const STATION: Money = 5_000;
/// Removing a bus stop.
pub const STATION_REMOVE: Money = 1_000;
/// Yearly upkeep per bus stop, charged monthly.
pub const STATION_UPKEEP: Money = 600;
/// How far a stop reaches in each direction for passengers and cargo (a
/// square): 3 legacy tiles, a 7x7 square. See `Sim::catchment_reach`.
pub const CATCHMENT_M: f32 = 36.0;

/// Knocking down a house: a base plus this much per resident.
pub const HOUSE_DEMOLISH: Money = 2_000;
pub const HOUSE_DEMOLISH_PER_RESIDENT: Money = 150;

/// A town council's fine for demolition, per 20 residents or workers (plus
/// one), at a rating just above refusing it. Placeholder value (cities hook;
/// economy tunes it).
pub const DEMOLITION_FINE: Money = 2_500;

/// Public opinion of a company, 0 to 100. New companies start here, and it
/// drifts back up to here (or `OPINION_SERVING` while it runs buses) by a
/// point a month.
pub const OPINION_START: u8 = 70;
pub const OPINION_SERVING: u8 = 80;
/// Points lost for knocking down a house: a base plus one per this many residents.
pub const OPINION_PER_HOUSE: u8 = 3;
pub const OPINION_RESIDENTS_PER_POINT: u16 = 15;
/// Below this, fewer people will ride the company's buses.
pub const OPINION_LOW: u8 = 50;

/// The share of would-be passengers who ride, given public opinion: all of
/// them at `OPINION_LOW` or above, falling to a quarter at zero.
pub fn ridership(opinion: u8) -> f32 {
    if opinion >= OPINION_LOW {
        1.0
    } else {
        0.25 + 0.75 * opinion as f32 / OPINION_LOW as f32
    }
}

/// Opinion points lost for knocking down a house with `residents` people.
pub fn demolish_opinion(residents: u16) -> u8 {
    OPINION_PER_HOUSE + (residents / OPINION_RESIDENTS_PER_POINT).min(20) as u8
}

/// Buying a bus.
pub const BUS_PRICE: Money = 30_000;
/// Selling a bus returns this share of the price, in percent.
pub const BUS_RESALE_PCT: Money = 60;
/// Yearly running cost of a bus, charged daily.
pub const BUS_RUNNING: Money = 8_000;
pub const BUS_CAPACITY: u32 = 30;
/// A bus's real top speed; it drives `km/h / TIME_SCALE` per game hour.
pub const BUS_SPEED_KMH: f32 = 48.0;
/// Ticks a bus stands at a stop to unload and load.
pub const BUS_DWELL: u32 = 6;

/// Building a truck stop.
pub const TRUCK_STOP: Money = 6_000;

/// Buying a truck.
pub const TRUCK_PRICE: Money = 40_000;
/// Yearly running cost of a truck, charged daily.
pub const TRUCK_RUNNING: Money = 10_000;
/// Tonnes a truck carries.
pub const TRUCK_CAPACITY: u32 = 20;

/// What a tonne of cargo pays on delivery: a base plus a rate per kilometre,
/// in cents. (The old per-tile rates times 1000 / 12 m.)
pub fn freight_rates(c: Cargo) -> (i64, i64) {
    match c {
        Cargo::Food => (400, 10_000),
        Cargo::Ore => (300, 8_333),
        Cargo::Steel => (500, 12_500),
        Cargo::Goods => (600, 15_000),
    }
}

/// Fare paid per passenger on delivery: a base plus a rate per kilometre, in
/// cents (50 cents a legacy 12 m tile).
pub const FARE_BASE_CENTS: i64 = 200;
pub const FARE_PER_KM_CENTS: i64 = 4_167;
/// A trip may take this many days plus one day per this many metres before
/// the fare falls (6 legacy tiles).
pub const FARE_GRACE_DAYS: u64 = 2;
pub const FARE_METRES_PER_DAY: u32 = 72;
/// Percent of the fare lost per day late, down to `FARE_MIN_PCT`.
pub const FARE_LATE_PCT_PER_DAY: i64 = 4;
pub const FARE_MIN_PCT: i64 = 30;

/// Inflation index meaning "1950 prices": basis points, 10 000 = 1.0.
pub const NO_INFLATION_BP: u32 = 10_000;

/// What things cost in this game: base values plus the inflation index. Only
/// the index is saved; the base values are game data and come from the
/// constants above (so retuning them reaches old saves too).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prices {
    /// Inflation since 1950 in basis points (10 000 = 1.0). An integer, so
    /// every machine gets the same prices.
    pub inflation_bp: u32,
    #[serde(skip)]
    pub road_tile: Money,
    #[serde(skip)]
    pub road_slope: Money,
    #[serde(skip)]
    pub road_remove: Money,
    #[serde(skip)]
    pub road_upkeep: Money,
    #[serde(skip)]
    pub bus_stop: Money,
    #[serde(skip)]
    pub truck_stop: Money,
    #[serde(skip)]
    pub stop_remove: Money,
    #[serde(skip)]
    pub stop_upkeep: Money,
    #[serde(skip)]
    pub house_demolish: Money,
    #[serde(skip)]
    pub house_demolish_per_resident: Money,
    #[serde(skip)]
    pub demolition_fine: Money,
    /// Passenger fares: cents per trip and per kilometre.
    #[serde(skip)]
    pub fare_base_cents: i64,
    #[serde(skip)]
    pub fare_per_km_cents: i64,
}

impl Default for Prices {
    fn default() -> Self {
        Self {
            inflation_bp: NO_INFLATION_BP,
            road_tile: ROAD_TILE,
            road_slope: ROAD_SLOPE,
            road_remove: ROAD_REMOVE,
            road_upkeep: ROAD_UPKEEP,
            bus_stop: STATION,
            truck_stop: TRUCK_STOP,
            stop_remove: STATION_REMOVE,
            stop_upkeep: STATION_UPKEEP,
            house_demolish: HOUSE_DEMOLISH,
            house_demolish_per_resident: HOUSE_DEMOLISH_PER_RESIDENT,
            demolition_fine: DEMOLITION_FINE,
            fare_base_cents: FARE_BASE_CENTS,
            fare_per_km_cents: FARE_PER_KM_CENTS,
        }
    }
}

impl Prices {
    /// A base value at today's prices.
    pub fn inflate(&self, base: Money) -> Money {
        base * self.inflation_bp as Money / NO_INFLATION_BP as Money
    }
}

/// Something a company pays for. `Sim::price` gives what it costs today.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Price {
    /// Building a road on a level tile.
    RoadTile,
    /// Extra per unit of height difference across a road tile.
    RoadSlope,
    RoadRemove,
    /// Yearly, per road tile.
    RoadUpkeep,
    /// Building a stop of this kind.
    Stop(StationKind),
    StopRemove,
    /// Yearly, per stop.
    StopUpkeep,
    /// Buying a vehicle of this kind.
    Vehicle(VehicleKind),
    /// Yearly running cost of a vehicle of this kind.
    Running(VehicleKind),
    /// Knocking down a house: a base plus a rate per resident.
    HouseDemolish,
    HouseDemolishPerResident,
    /// A town council's demolition fine (see `Sim::demolition_fine`).
    DemolitionFine,
}

impl super::Sim {
    /// What `p` costs today.
    pub fn price(&self, p: Price) -> Money {
        let t = &self.prices;
        let base = match p {
            Price::RoadTile => t.road_tile,
            Price::RoadSlope => t.road_slope,
            Price::RoadRemove => t.road_remove,
            Price::RoadUpkeep => t.road_upkeep,
            Price::Stop(StationKind::Bus) => t.bus_stop,
            Price::Stop(StationKind::Truck) => t.truck_stop,
            Price::StopRemove => t.stop_remove,
            Price::StopUpkeep => t.stop_upkeep,
            Price::Vehicle(k) => k.spec().price,
            Price::Running(k) => k.spec().running,
            Price::HouseDemolish => t.house_demolish,
            Price::HouseDemolishPerResident => t.house_demolish_per_resident,
            Price::DemolitionFine => t.demolition_fine,
        };
        t.inflate(base)
    }

    /// What knocking down a house with `residents` people costs.
    pub fn demolish_cost(&self, residents: u16) -> Money {
        self.price(Price::HouseDemolish)
            + self.price(Price::HouseDemolishPerResident) * residents as Money
    }

    /// What one passenger or tonne pays on delivery after a trip of `metres`
    /// (Manhattan distance between the stops) that took `days` days: a base
    /// plus a rate per kilometre, less for each day over the allowance.
    /// Integer maths only.
    pub fn delivery_pay(&self, what: Carries, metres: u32, days: u64) -> Money {
        let (base, per_km) = match what {
            Carries::Passengers => (self.prices.fare_base_cents, self.prices.fare_per_km_cents),
            Carries::Cargo(c) => freight_rates(c),
        };
        let full = self
            .prices
            .inflate(base + (per_km * metres as i64 + 500) / 1000);
        let allowed = FARE_GRACE_DAYS + (metres / FARE_METRES_PER_DAY) as u64;
        let late = days.saturating_sub(allowed) as i64;
        let pct = (100 - late * FARE_LATE_PCT_PER_DAY).max(FARE_MIN_PCT);
        full * pct / 100 / 100
    }
}

/// "$1,234,567" or "-$1,234".
pub fn fmt_money(v: Money) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}${out}", if v < 0 { "-" } else { "" })
}

/// "$1.2M", "$350K", "$900": short form for tight spaces.
pub fn fmt_money_short(v: Money) -> String {
    let sign = if v < 0 { "-" } else { "" };
    let a = v.unsigned_abs();
    if a >= 1_000_000 {
        format!("{sign}${:.1}M", a as f64 / 1e6)
    } else if a >= 10_000 {
        format!("{sign}${}K", a / 1000)
    } else {
        format!("{sign}${a}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_are_the_old_constants() {
        let w = crate::world::World::flat(1, 1, 0);
        let sim = crate::sim::Sim::new(&w, 1);
        let cases = [
            (Price::RoadTile, ROAD_TILE),
            (Price::RoadSlope, ROAD_SLOPE),
            (Price::RoadRemove, ROAD_REMOVE),
            (Price::RoadUpkeep, ROAD_UPKEEP),
            (Price::Stop(StationKind::Bus), STATION),
            (Price::Stop(StationKind::Truck), TRUCK_STOP),
            (Price::StopRemove, STATION_REMOVE),
            (Price::StopUpkeep, STATION_UPKEEP),
            (Price::Vehicle(VehicleKind::Bus), BUS_PRICE),
            (Price::Vehicle(VehicleKind::Truck), TRUCK_PRICE),
            (Price::Running(VehicleKind::Bus), BUS_RUNNING),
            (Price::Running(VehicleKind::Truck), TRUCK_RUNNING),
            (Price::HouseDemolish, HOUSE_DEMOLISH),
            (Price::HouseDemolishPerResident, HOUSE_DEMOLISH_PER_RESIDENT),
        ];
        for (p, want) in cases {
            assert_eq!(sim.price(p), want, "{p:?}");
        }
    }

    #[test]
    fn money_formats_with_separators() {
        assert_eq!(fmt_money(1_000_000), "$1,000,000");
        assert_eq!(fmt_money(-1234), "-$1,234");
        assert_eq!(fmt_money(0), "$0");
        assert_eq!(fmt_money(999), "$999");
        assert_eq!(fmt_money_short(1_250_000), "$1.2M");
        assert_eq!(fmt_money_short(-35_000), "-$35K");
    }

    #[test]
    fn inflation_scales_every_price() {
        let w = crate::world::World::flat(1, 1, 0);
        let mut sim = crate::sim::Sim::new(&w, 0);
        sim.prices.inflation_bp = 15_000;
        assert_eq!(sim.price(Price::RoadTile), ROAD_TILE * 3 / 2);
        assert_eq!(
            sim.price(Price::Vehicle(VehicleKind::Bus)),
            BUS_PRICE * 3 / 2
        );
        let fare = |s: &crate::sim::Sim| s.delivery_pay(Carries::Passengers, 4800, 0);
        let before = fare(&crate::sim::Sim::new(&w, 0));
        assert_eq!(fare(&sim), before * 3 / 2);
        // Only the index is saved.
        let json = serde_json::to_string(&sim.prices).unwrap();
        assert_eq!(json, r#"{"inflation_bp":15000}"#);
        let back: Prices = serde_json::from_str(&json).unwrap();
        assert_eq!(back, sim.prices);
        let old: Prices = serde_json::from_str("{}").unwrap();
        assert_eq!(old, Prices::default());
    }

    #[test]
    fn fares_grow_with_distance_and_fall_when_late() {
        let w = crate::world::World::flat(1, 1, 0);
        let sim = crate::sim::Sim::new(&w, 0);
        let fare = |m, d| sim.delivery_pay(Carries::Passengers, m, d);
        // 40 legacy tiles is 480 m.
        assert_eq!(fare(0, 0), 2);
        assert_eq!(fare(480, 0), 22);
        assert!(fare(480, 30) < fare(480, 5));
        assert!(fare(480, 1000) >= 22 * FARE_MIN_PCT / 100);
        // A tonne of food: $4 plus $1.20 a tile.
        assert_eq!(sim.delivery_pay(Carries::Cargo(Cargo::Food), 120, 0), 16);
        // Per-km rates give the old per-tile cents at 12 m a tile.
        for tiles in [1u32, 10, 40, 100] {
            let m = tiles * 12;
            assert_eq!(
                (FARE_PER_KM_CENTS * m as i64 + 500) / 1000,
                50 * tiles as i64
            );
        }
    }
}
