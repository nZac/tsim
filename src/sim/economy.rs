//! Prices and rates. Every number that balances the game lives here so it can be
//! tuned in one place. Money is whole dollars.
//!
//! The constants are base values in 1950 US dollars, per metre (per km) or per
//! unit, so they hold whatever size a tile is. What a company pays goes
//! through the `Prices` table on `Sim` (`Sim::price`, `Sim::delivery_pay`,
//! `Sim::demolish_cost`, `Sim::resale`), which converts to tiles with
//! `Sim::scale` and applies the inflation index; sim code never reads a price
//! constant directly. Sources and reasoning: `docs/ai/economy.md`.

use crate::sim::difficulty::scale;
use crate::sim::industry::Cargo;
use crate::sim::stations::StationKind;
use crate::sim::vehicles::{Carries, Vehicle, VehicleKind};
use crate::world::TIME_SCALE;
use serde::{Deserialize, Serialize};

pub type Money = i64;

/// Cash every company starts with: a small 1950 bus or haulage firm's
/// capital, enough for a first road, stops and a handful of vehicles.
pub const START_MONEY: Money = 300_000;

/// Building a two-lane paved road on level ground, per kilometre ($72,000 a
/// mile: a 1950 rural two-lane highway with grading and drainage).
pub const ROAD_PER_KM: Money = 45_000;
/// Extra for a sloping tile, in percent of the level price per unit of height
/// difference across the tile (cut and fill, retaining walls).
pub const ROAD_SLOPE_PCT: Money = 50;
/// Steepest tile a road can be built on (height difference across its corners).
pub const ROAD_MAX_SLOPE: f32 = 3.0;
/// Tearing up road, per kilometre.
pub const ROAD_REMOVE_PER_KM: Money = 6_000;
/// Yearly upkeep of road, per kilometre, charged monthly.
pub const ROAD_UPKEEP_PER_KM: Money = 1_000;

/// Laying single heavy-rail track, per kilometre: grading, ballast, sleepers
/// and rail (a 1950 single-track main line ran about $100k-150k a km).
pub const RAIL_PER_KM: Money = 120_000;
/// Extra for a sloping tile getting track, in percent of a level tile's price
/// per unit of height difference across the tile.
pub const RAIL_SLOPE_PCT: Money = 50;
/// Lifting track, per kilometre.
pub const RAIL_REMOVE_PER_KM: Money = 12_000;
/// Yearly upkeep of track, per kilometre, charged monthly.
pub const RAIL_UPKEEP_PER_KM: Money = 2_500;

/// Monorail guideway per kilometre: an elevated beam on pillars, dearer than
/// ground-level heavy rail (Seattle's 1962 line cost several times it).
pub const MONO_PER_KM: Money = 400_000;
/// Slope extra, percent of a level tile per unit of height difference: pillars
/// just get taller, so less than heavy rail's earthworks.
pub const MONO_SLOPE_PCT: Money = 30;
/// Taking the beam and pillars down, per kilometre.
pub const MONO_REMOVE_PER_KM: Money = 40_000;
/// Yearly upkeep per kilometre, charged monthly: a concrete beam needs
/// little (no ballast, no sleepers).
pub const MONO_UPKEEP_PER_KM: Money = 1_500;
/// A monorail station's building, once per station.
pub const MONO_STATION: Money = 60_000;
/// Elevated platform per kilometre, and taking it down.
pub const MONO_PLATFORM_PER_KM: Money = 900_000;
pub const MONO_PLATFORM_REMOVE_PER_KM: Money = 90_000;
/// A monorail's driving car (the "locomotive"), and its yearly running cost:
/// electric and driver-only.
pub const MONO_POWER_PRICE: Money = 150_000;
pub const MONO_POWER_RUNNING: Money = 24_000;
/// A monorail passenger car.
pub const MONO_CAR_PRICE: Money = 60_000;
pub const MONO_CAR_RUNNING: Money = 2_500;
pub const MONO_CAR_CAPACITY: u32 = 80;
/// Laying tram track in an existing road, per kilometre: rails, ties and
/// paving cut into the street (a 1950 street railway ran about $60k a km).
pub const TRAM_PER_KM: Money = 40_000;
/// Lifting tram track from a road, per kilometre.
pub const TRAM_REMOVE_PER_KM: Money = 4_000;
/// Yearly upkeep of tram track, per kilometre, charged monthly.
pub const TRAM_UPKEEP_PER_KM: Money = 800;

/// Placing a block signal, a path signal, and removing either.
pub const SIGNAL_BLOCK: Money = 1_500;
pub const SIGNAL_PATH: Money = 3_000;
pub const SIGNAL_REMOVE: Money = 300;

/// Building a bus stop: sign, shelter and a paved bay.
pub const STATION: Money = 1_500;
/// Building a truck stop: a paved loading yard with a small dock.
pub const TRUCK_STOP: Money = 5_000;
/// Removing a stop.
pub const STATION_REMOVE: Money = 400;
/// A rail station's building (booking hall, shelters, signage), once per station.
pub const RAIL_STATION: Money = 25_000;
/// Platform per kilometre: edge, surfacing and canopy; per tile it is priced by length.
pub const RAIL_PLATFORM_PER_KM: Money = 400_000;
/// Taking a platform up, per kilometre.
pub const RAIL_PLATFORM_REMOVE_PER_KM: Money = 40_000;
/// Yearly upkeep per stop, charged monthly.
pub const STATION_UPKEEP: Money = 120;
/// How far a stop reaches in each direction for passengers and cargo (a
/// square): 3 legacy tiles, a 7x7 square. See `Sim::catchment_reach`.
pub const CATCHMENT_M: f32 = 36.0;

/// Knocking down a house: wrecking it, plus buying out the property at about
/// $1,500 a resident (the 1950 median home was worth $7,354 and held 3.4
/// people; rented and shared homes are worth less per head).
pub const HOUSE_DEMOLISH: Money = 800;
pub const HOUSE_DEMOLISH_PER_RESIDENT: Money = 1_500;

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

/// Buying a city bus (a 1950 GM "old look" diesel was about $16,000).
pub const BUS_PRICE: Money = 16_000;
/// Selling a vehicle returns this share of today's new price, in percent,
/// when it is new...
pub const BUS_RESALE_PCT: Money = 75;
/// ...less this much for every full year of age...
pub const RESALE_PCT_PER_YEAR: Money = 8;
/// ...down to its scrap value.
pub const RESALE_MIN_PCT: Money = 10;
/// Yearly running cost of a bus, charged daily: drivers, fuel, tyres,
/// repairs and insurance.
pub const BUS_RUNNING: Money = 10_000;
pub const BUS_CAPACITY: u32 = 30;
/// A bus's real top speed; it drives `km/h / TIME_SCALE` per game hour.
pub const BUS_SPEED_KMH: f32 = 48.0;
/// Ticks a bus stands at a stop to unload and load.
pub const BUS_DWELL: u32 = 6;

/// Buying a truck: a tractor and semi-trailer.
pub const TRUCK_PRICE: Money = 14_000;
/// Yearly running cost of a truck, charged daily.
pub const TRUCK_RUNNING: Money = 10_000;
/// Tonnes a truck carries.
pub const TRUCK_CAPACITY: u32 = 20;

/// Buying a diesel-electric locomotive (a 1950 road switcher or freight unit
/// cost $110-200k).
pub const LOCO_PRICE: Money = 120_000;
/// Yearly running cost of a locomotive, charged daily: crew, fuel, servicing.
pub const LOCO_RUNNING: Money = 40_000;
/// A passenger coach, and what it holds.
pub const COACH_PRICE: Money = 45_000;
pub const COACH_RUNNING: Money = 4_000;
pub const COACH_CAPACITY: u32 = 60;
/// A freight wagon (box, hopper or flat car), and the tonnes it holds.
pub const WAGON_PRICE: Money = 6_000;
pub const WAGON_RUNNING: Money = 800;
pub const WAGON_CAPACITY: u32 = 40;
/// A locomotive's real top speed in km/h; coaches are good for 110, freight
/// wagons for 80, and a train runs at its slowest part.
pub const LOCO_SPEED_KMH: f32 = 100.0;
/// Ticks a train stands at a station to unload and load.
pub const TRAIN_DWELL: u32 = 12;

/// Buying a streetcar (a 1950 PCC car cost about $35,000). A tram is one
/// car; its price is all in the vehicle, none in `CarClass::Tram`.
pub const TRAM_PRICE: Money = 38_000;
/// Yearly running cost of a tram, charged daily: motorman, power, upkeep.
pub const TRAM_RUNNING: Money = 12_000;
/// Passengers a tram holds, seated and standing.
pub const TRAM_CAPACITY: u32 = 70;
/// A tram's real top speed in km/h (street running).
pub const TRAM_SPEED_KMH: f32 = 50.0;
/// Ticks a tram stands at a stop to unload and load.
pub const TRAM_DWELL: u32 = 8;

/// How many real passenger- or tonne-kilometres one carried in the game
/// stands for. Time is compressed by `TIME_SCALE`, so a vehicle covers a tiny
/// share of a real year's distance; paying 1950 per-km rates on that alone
/// would earn nothing. Tied to `TIME_SCALE` so a vehicle's yearly takings
/// stay put if time compression is retuned: a busy bus earns about what a
/// 1950 bus did in a year.
pub const TRAFFIC_FACTOR: i64 = TIME_SCALE as i64 * 3 / 13;

/// Passenger fare: a boarding fare in cents plus a rate per kilometre in
/// mills (tenths of a cent): 1950 intercity coach fares were about 1.8 cents
/// a mile, 1.1 a km.
pub const FARE_BASE_CENTS: i64 = 10;
pub const FARE_MILLS_PER_KM: i64 = 11;

/// What a tonne of cargo pays: a loading charge in cents and a rate per
/// tonne-kilometre in mills. 1950 motor freight averaged about 5.5 cents a
/// ton-mile (3.4 a tonne-km); bulk ore paid less, finished goods more.
pub fn freight_mills(c: Cargo) -> (i64, i64) {
    match c {
        Cargo::Food => (150, 30),
        Cargo::Ore => (100, 20),
        Cargo::Steel => (200, 35),
        Cargo::Goods => (250, 45),
    }
}

/// What a tonne of cargo pays on delivery at base prices: a base plus a rate
/// per game kilometre (`TRAFFIC_FACTOR` applied), both in cents.
pub fn freight_rates(c: Cargo) -> (i64, i64) {
    let (base, mills) = freight_mills(c);
    (base, mills * TRAFFIC_FACTOR / 10)
}

/// A trip may take this many days plus one day per this many metres before
/// the fare falls (6 legacy tiles).
pub const FARE_GRACE_DAYS: u64 = 2;
pub const FARE_METRES_PER_DAY: u32 = 72;
/// Percent of the fare lost per day late, down to `FARE_MIN_PCT`.
pub const FARE_LATE_PCT_PER_DAY: i64 = 4;
pub const FARE_MIN_PCT: i64 = 30;

/// Inflation index meaning "1950 prices": basis points, 10 000 = 1.0.
pub const NO_INFLATION_BP: u32 = 10_000;

/// US consumer price inflation by year (BLS CPI-U, annual average change), in
/// basis points. Each 1 January the index grows by the year just ended.
#[rustfmt::skip]
pub const CPI_BP: [(i32, i64); 75] = [
    (1950, 130), (1951, 790), (1952, 190), (1953, 80), (1954, 70),
    (1955, -40), (1956, 150), (1957, 330), (1958, 280), (1959, 70),
    (1960, 170), (1961, 100), (1962, 100), (1963, 130), (1964, 130),
    (1965, 160), (1966, 290), (1967, 310), (1968, 420), (1969, 550),
    (1970, 570), (1971, 440), (1972, 320), (1973, 620), (1974, 1100),
    (1975, 910), (1976, 580), (1977, 650), (1978, 760), (1979, 1130),
    (1980, 1350), (1981, 1030), (1982, 620), (1983, 320), (1984, 430),
    (1985, 360), (1986, 190), (1987, 360), (1988, 410), (1989, 480),
    (1990, 540), (1991, 420), (1992, 300), (1993, 300), (1994, 260),
    (1995, 280), (1996, 290), (1997, 230), (1998, 160), (1999, 220),
    (2000, 340), (2001, 280), (2002, 160), (2003, 230), (2004, 270),
    (2005, 340), (2006, 320), (2007, 280), (2008, 380), (2009, -40),
    (2010, 160), (2011, 320), (2012, 210), (2013, 150), (2014, 160),
    (2015, 10), (2016, 130), (2017, 210), (2018, 240), (2019, 180),
    (2020, 120), (2021, 470), (2022, 800), (2023, 410), (2024, 290),
];
/// Inflation for years outside the table, in basis points.
pub const CPI_DEFAULT_BP: i64 = 300;

/// Inflation over `year`, in basis points.
pub fn inflation_bp(year: i32) -> i64 {
    CPI_BP
        .iter()
        .find(|(y, _)| *y == year)
        .map_or(CPI_DEFAULT_BP, |&(_, bp)| bp)
}

/// What things cost in this game: base values plus the inflation index. Only
/// the index is saved; the base values are game data and come from the
/// constants above (so retuning them reaches old saves too).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prices {
    /// Inflation since 1950 in basis points (10 000 = 1.0). An integer, so
    /// every machine gets the same prices.
    pub inflation_bp: u32,
    /// Road per kilometre: building on level ground, removing, yearly upkeep.
    #[serde(skip)]
    pub road_per_km: Money,
    #[serde(skip)]
    pub road_slope_pct: Money,
    #[serde(skip)]
    pub road_remove_per_km: Money,
    #[serde(skip)]
    pub road_upkeep_per_km: Money,
    /// Rail per kilometre: laying, removing, yearly upkeep; slope extra.
    #[serde(skip)]
    pub rail_per_km: Money,
    #[serde(skip)]
    pub rail_slope_pct: Money,
    #[serde(skip)]
    pub rail_remove_per_km: Money,
    #[serde(skip)]
    pub rail_upkeep_per_km: Money,
    /// Monorail: the same items as rail, plus its driving car.
    #[serde(skip)]
    pub mono_per_km: Money,
    #[serde(skip)]
    pub mono_slope_pct: Money,
    #[serde(skip)]
    pub mono_remove_per_km: Money,
    #[serde(skip)]
    pub mono_upkeep_per_km: Money,
    #[serde(skip)]
    pub mono_station: Money,
    #[serde(skip)]
    pub mono_platform_per_km: Money,
    #[serde(skip)]
    pub mono_platform_remove_per_km: Money,
    #[serde(skip)]
    pub mono_power: Money,
    #[serde(skip)]
    pub mono_power_running: Money,
    /// Tram track per kilometre: laying, removing, yearly upkeep.
    #[serde(skip)]
    pub tram_per_km: Money,
    #[serde(skip)]
    pub tram_remove_per_km: Money,
    #[serde(skip)]
    pub tram_upkeep_per_km: Money,
    #[serde(skip)]
    pub signal_block: Money,
    #[serde(skip)]
    pub signal_path: Money,
    #[serde(skip)]
    pub signal_remove: Money,
    #[serde(skip)]
    pub bus_stop: Money,
    #[serde(skip)]
    pub truck_stop: Money,
    #[serde(skip)]
    pub rail_station: Money,
    #[serde(skip)]
    pub rail_platform_per_km: Money,
    #[serde(skip)]
    pub rail_platform_remove_per_km: Money,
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
    /// Passenger fares: cents per trip and per game kilometre.
    #[serde(skip)]
    pub fare_base_cents: i64,
    #[serde(skip)]
    pub fare_per_km_cents: i64,
}

impl Default for Prices {
    fn default() -> Self {
        Self {
            inflation_bp: NO_INFLATION_BP,
            road_per_km: ROAD_PER_KM,
            road_slope_pct: ROAD_SLOPE_PCT,
            road_remove_per_km: ROAD_REMOVE_PER_KM,
            road_upkeep_per_km: ROAD_UPKEEP_PER_KM,
            rail_per_km: RAIL_PER_KM,
            rail_slope_pct: RAIL_SLOPE_PCT,
            rail_remove_per_km: RAIL_REMOVE_PER_KM,
            rail_upkeep_per_km: RAIL_UPKEEP_PER_KM,
            mono_per_km: MONO_PER_KM,
            mono_slope_pct: MONO_SLOPE_PCT,
            mono_remove_per_km: MONO_REMOVE_PER_KM,
            mono_upkeep_per_km: MONO_UPKEEP_PER_KM,
            mono_station: MONO_STATION,
            mono_platform_per_km: MONO_PLATFORM_PER_KM,
            mono_platform_remove_per_km: MONO_PLATFORM_REMOVE_PER_KM,
            mono_power: MONO_POWER_PRICE,
            mono_power_running: MONO_POWER_RUNNING,
            tram_per_km: TRAM_PER_KM,
            tram_remove_per_km: TRAM_REMOVE_PER_KM,
            tram_upkeep_per_km: TRAM_UPKEEP_PER_KM,
            signal_block: SIGNAL_BLOCK,
            signal_path: SIGNAL_PATH,
            signal_remove: SIGNAL_REMOVE,
            bus_stop: STATION,
            truck_stop: TRUCK_STOP,
            rail_station: RAIL_STATION,
            rail_platform_per_km: RAIL_PLATFORM_PER_KM,
            rail_platform_remove_per_km: RAIL_PLATFORM_REMOVE_PER_KM,
            stop_remove: STATION_REMOVE,
            stop_upkeep: STATION_UPKEEP,
            house_demolish: HOUSE_DEMOLISH,
            house_demolish_per_resident: HOUSE_DEMOLISH_PER_RESIDENT,
            demolition_fine: DEMOLITION_FINE,
            fare_base_cents: FARE_BASE_CENTS,
            fare_per_km_cents: FARE_MILLS_PER_KM * TRAFFIC_FACTOR / 10,
        }
    }
}

impl Prices {
    /// A base value at today's prices.
    pub fn inflate(&self, base: Money) -> Money {
        base * self.inflation_bp as Money / NO_INFLATION_BP as Money
    }

    /// The price level as a multiple of 1950's: 1.0 at the start.
    pub fn level(&self) -> f64 {
        self.inflation_bp as f64 / NO_INFLATION_BP as f64
    }

    /// Grows the index by `bp` basis points (rounded, never below 1).
    pub fn apply_inflation(&mut self, bp: i64) {
        let next = (self.inflation_bp as i64 * (10_000 + bp) + 5_000) / 10_000;
        self.inflation_bp = next.clamp(1, u32::MAX as i64) as u32;
    }
}

/// Something a company pays for. `Sim::price` gives what it costs today.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Price {
    /// Building a road on one level tile.
    RoadTile,
    /// Extra per unit of height difference across a road tile.
    RoadSlope,
    /// Removing road from one tile.
    RoadRemove,
    /// Yearly, per road tile.
    RoadUpkeep,
    /// Laying heavy-rail track, per kilometre (track is charged by length).
    RailTrack,
    /// Extra per unit of height difference across a tile getting new track.
    RailSlope,
    /// Removing the track from one tile.
    RailRemove,
    /// Yearly, per track tile.
    RailUpkeep,
    /// Monorail guideway: per kilometre, slope extra, removing a tile, yearly
    /// per tile.
    MonoTrack,
    MonoSlope,
    MonoRemove,
    MonoUpkeep,
    /// A monorail station's building, and its platform per tile (and removal).
    MonoStation,
    MonoPlatform,
    MonoPlatformRemove,
    /// A monorail's driving car, and its yearly running cost.
    MonoPower,
    MonoPowerRunning,
    /// Laying tram track (per kilometre), removing it from one tile, and its
    /// yearly upkeep per tile. Tram track goes in a road: no slope charge.
    TramTrack,
    TramRemove,
    TramUpkeep,
    /// Placing a signal of this kind, and taking one away.
    Signal(super::rail::SignalKind),
    SignalRemove,
    /// Building a stop of this kind (a rail station's building, once).
    Stop(StationKind),
    /// Platform on one tile of a rail station.
    RailPlatform,
    /// Taking the platform off one tile.
    RailPlatformRemove,
    StopRemove,
    /// Yearly, per stop.
    StopUpkeep,
    /// Buying a vehicle of this kind (a train: its locomotive).
    Vehicle(VehicleKind),
    /// Buying a car for a train, and its yearly running cost.
    Car(crate::sim::rail::train::CarClass),
    CarRunning(crate::sim::rail::train::CarClass),
    /// Yearly running cost of a vehicle of this kind.
    Running(VehicleKind),
    /// Knocking down a house: a base plus a rate per resident.
    HouseDemolish,
    HouseDemolishPerResident,
    /// A town council's demolition fine (see `Sim::demolition_fine`).
    DemolitionFine,
}

impl super::Sim {
    /// A per-kilometre base value for one tile of this world.
    fn per_tile(&self, per_km: Money) -> Money {
        (per_km as f64 * self.scale.metres_per_tile as f64 / 1000.0).round() as Money
    }

    /// What `p` costs today.
    pub fn price(&self, p: Price) -> Money {
        let t = &self.prices;
        let base = match p {
            Price::RoadTile => self.per_tile(t.road_per_km),
            Price::RoadSlope => self.per_tile(t.road_per_km) * t.road_slope_pct / 100,
            Price::RoadRemove => self.per_tile(t.road_remove_per_km),
            Price::RoadUpkeep => self.per_tile(t.road_upkeep_per_km),
            Price::RailTrack => t.rail_per_km,
            Price::RailSlope => self.per_tile(t.rail_per_km) * t.rail_slope_pct / 100,
            Price::RailRemove => self.per_tile(t.rail_remove_per_km),
            Price::RailUpkeep => self.per_tile(t.rail_upkeep_per_km),
            Price::MonoTrack => t.mono_per_km,
            Price::MonoSlope => self.per_tile(t.mono_per_km) * t.mono_slope_pct / 100,
            Price::MonoRemove => self.per_tile(t.mono_remove_per_km),
            Price::MonoUpkeep => self.per_tile(t.mono_upkeep_per_km),
            Price::MonoStation => t.mono_station,
            Price::MonoPlatform => self.per_tile(t.mono_platform_per_km),
            Price::MonoPlatformRemove => self.per_tile(t.mono_platform_remove_per_km),
            Price::MonoPower => t.mono_power,
            Price::MonoPowerRunning => t.mono_power_running,
            Price::TramTrack => t.tram_per_km,
            Price::TramRemove => self.per_tile(t.tram_remove_per_km),
            Price::TramUpkeep => self.per_tile(t.tram_upkeep_per_km),
            Price::Signal(super::rail::SignalKind::Block) => t.signal_block,
            Price::Signal(super::rail::SignalKind::Path) => t.signal_path,
            Price::SignalRemove => t.signal_remove,
            Price::Stop(StationKind::Bus) => t.bus_stop,
            Price::Stop(StationKind::Truck) => t.truck_stop,
            Price::Stop(StationKind::Rail) => t.rail_station,
            Price::RailPlatform => self.per_tile(t.rail_platform_per_km),
            Price::RailPlatformRemove => self.per_tile(t.rail_platform_remove_per_km),
            Price::StopRemove => t.stop_remove,
            Price::StopUpkeep => t.stop_upkeep,
            Price::Vehicle(k) => k.spec().price,
            Price::Running(k) => k.spec().running,
            Price::Car(c) => c.price(),
            Price::CarRunning(c) => c.running(),
            Price::HouseDemolish => t.house_demolish,
            Price::HouseDemolishPerResident => t.house_demolish_per_resident,
            Price::DemolitionFine => t.demolition_fine,
        };
        scale(t.inflate(base), self.price_pct(p))
    }

    /// The difficulty's percentage for what `p` is: running cost, upkeep, or
    /// something built or bought.
    fn price_pct(&self, p: Price) -> i64 {
        let r = self.difficulty.rules();
        match p {
            Price::Running(_) | Price::CarRunning(_) | Price::MonoPowerRunning => r.running_pct,
            Price::RoadUpkeep
            | Price::RailUpkeep
            | Price::MonoUpkeep
            | Price::TramUpkeep
            | Price::StopUpkeep => r.upkeep_pct,
            _ => r.build_pct,
        }
    }

    /// What knocking down a house with `residents` people costs: wrecking it
    /// plus buying out the people who live there.
    pub fn demolish_cost(&self, residents: u16) -> Money {
        self.price(Price::HouseDemolish)
            + self.price(Price::HouseDemolishPerResident) * residents as Money
    }

    /// What selling vehicle `v` brings in today: a share of today's new
    /// price (so used values follow inflation) that falls with its age.
    pub fn resale(&self, v: &Vehicle) -> Money {
        let years = (self.day().saturating_sub(v.bought_day) / 365) as Money;
        let pct = (BUS_RESALE_PCT - RESALE_PCT_PER_YEAR * years).max(RESALE_MIN_PCT);
        self.vehicle_value(v) * pct / 100
    }

    /// Inflation over the year just ended, applied on 1 January.
    pub(super) fn inflate_year(&mut self) {
        let year = self.date().year - 1;
        self.prices.apply_inflation(inflation_bp(year));
    }

    /// Fare or freight rate in cents at today's prices: (base, per kilometre).
    pub fn rate_cents(&self, what: Carries) -> (i64, i64) {
        let (base, per_km) = self.base_rate_cents(what);
        (self.prices.inflate(base), self.prices.inflate(per_km))
    }

    fn base_rate_cents(&self, what: Carries) -> (i64, i64) {
        match what {
            Carries::Passengers => (self.prices.fare_base_cents, self.prices.fare_per_km_cents),
            Carries::Cargo(c) => freight_rates(c),
        }
    }

    /// What one passenger or tonne pays on delivery after a trip of `metres`
    /// (Manhattan distance between the stops) that took `days` days: a base
    /// plus a rate per kilometre, less for each day over the allowance.
    /// Integer maths only.
    pub fn delivery_pay(&self, what: Carries, metres: u32, days: u64) -> Money {
        let (base, per_km) = self.base_rate_cents(what);
        let full = self
            .prices
            .inflate(base + (per_km * metres as i64 + 500) / 1000);
        let allowed = FARE_GRACE_DAYS + (metres / FARE_METRES_PER_DAY) as u64;
        let late = days.saturating_sub(allowed) as i64;
        let pct = (100 - late * FARE_LATE_PCT_PER_DAY).max(FARE_MIN_PCT);
        scale(full * pct / 100, self.difficulty.rules().pay_pct) / 100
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
    fn prices_come_from_the_base_values() {
        let w = crate::world::World::flat_at(1, 1, 0, crate::world::Scale::LEGACY);
        let sim = crate::sim::Sim::new(&w, 1);
        // Road is priced per km: a 12 m tile is 12/1000 of it.
        let cases = [
            (Price::RoadTile, 540),
            (Price::RoadSlope, 270),
            (Price::RoadRemove, 72),
            (Price::RoadUpkeep, 12),
            (Price::Stop(StationKind::Bus), STATION),
            (Price::Stop(StationKind::Truck), TRUCK_STOP),
            (Price::Stop(StationKind::Rail), RAIL_STATION),
            (Price::RailPlatform, 4_800),
            (Price::RailPlatformRemove, 480),
            (Price::StopRemove, STATION_REMOVE),
            (Price::StopUpkeep, STATION_UPKEEP),
            (Price::Vehicle(VehicleKind::Bus), BUS_PRICE),
            (Price::Vehicle(VehicleKind::Truck), TRUCK_PRICE),
            (Price::Running(VehicleKind::Bus), BUS_RUNNING),
            (Price::Running(VehicleKind::Truck), TRUCK_RUNNING),
            (Price::Vehicle(VehicleKind::Train), LOCO_PRICE),
            (Price::Running(VehicleKind::Train), LOCO_RUNNING),
            (
                Price::Car(crate::sim::rail::train::CarClass::Coach),
                COACH_PRICE,
            ),
            (
                Price::Car(crate::sim::rail::train::CarClass::Wagon),
                WAGON_PRICE,
            ),
            (
                Price::Car(crate::sim::rail::train::CarClass::Monorail),
                MONO_CAR_PRICE,
            ),
            (Price::MonoTrack, MONO_PER_KM),
            (Price::MonoRemove, 480),
            (Price::MonoUpkeep, 18),
            (Price::MonoPlatform, 10_800),
            (Price::MonoStation, MONO_STATION),
            (Price::MonoPower, MONO_POWER_PRICE),
            (Price::HouseDemolish, HOUSE_DEMOLISH),
            (Price::HouseDemolishPerResident, HOUSE_DEMOLISH_PER_RESIDENT),
            (Price::TramTrack, TRAM_PER_KM),
            (Price::TramRemove, 48),
            (Price::TramUpkeep, 10),
            (Price::Vehicle(VehicleKind::Tram), TRAM_PRICE),
            (Price::Running(VehicleKind::Tram), TRAM_RUNNING),
            (Price::Car(crate::sim::rail::train::CarClass::Tram), 0),
            (Price::RailTrack, RAIL_PER_KM),
            (Price::RailSlope, 720),
            (Price::RailRemove, 144),
            (Price::RailUpkeep, 30),
            (
                Price::Signal(crate::sim::rail::SignalKind::Block),
                SIGNAL_BLOCK,
            ),
            (
                Price::Signal(crate::sim::rail::SignalKind::Path),
                SIGNAL_PATH,
            ),
            (Price::SignalRemove, SIGNAL_REMOVE),
        ];
        for (p, want) in cases {
            assert_eq!(sim.price(p), want, "{p:?}");
        }
    }

    #[test]
    fn road_prices_follow_the_tile_size() {
        let w = crate::world::World::flat_at(1, 1, 0, crate::world::Scale::LEGACY);
        let mut sim = crate::sim::Sim::new(&w, 0);
        assert_eq!(sim.price(Price::RoadTile), 540);
        sim.scale = crate::world::Scale::NEW;
        assert_eq!(sim.price(Price::RoadTile), 270);
        assert_eq!(sim.price(Price::RoadUpkeep), 6);
        assert_eq!(
            sim.price(Price::Vehicle(VehicleKind::Bus)),
            BUS_PRICE,
            "vehicles don't care"
        );
    }

    #[test]
    fn inflation_follows_the_cpi_each_january() {
        let w = crate::world::World::flat(1, 1, 0);
        let mut sim = crate::sim::Sim::new(&w, 0);
        while sim.date().year < 1951 {
            sim.step(&w);
        }
        // 1950's 1.3% lands on 1 January 1951.
        assert_eq!(sim.prices.inflation_bp, 10_130);
        assert_eq!(
            sim.price(Price::Vehicle(VehicleKind::Bus)),
            BUS_PRICE * 10_130 / 10_000
        );
        let mut p = Prices::default();
        for year in 1950..2025 {
            p.apply_inflation(inflation_bp(year));
        }
        // CPI-U went from 24.1 (1950) to 313.7 (2024 average): 13x.
        assert!((12.5..13.5).contains(&p.level()), "{}", p.level());
        assert_eq!(inflation_bp(2100), CPI_DEFAULT_BP);
        // Deflation lowers it; it never overflows or hits zero.
        let mut q = Prices::default();
        q.apply_inflation(-40);
        assert_eq!(q.inflation_bp, 9_960);
        q.inflation_bp = u32::MAX - 1;
        q.apply_inflation(1000);
        assert_eq!(q.inflation_bp, u32::MAX);
    }

    #[test]
    fn resale_follows_todays_price_and_falls_with_age() {
        let w = crate::world::World::flat(1, 1, 0);
        let mut sim = crate::sim::Sim::new(&w, 0);
        let v: Vehicle = serde_json::from_value(serde_json::json!({
            "id": 1, "owner": 0, "name": "BUS 1", "kind": "bus", "route": [],
            "next": 0, "state": {"Loading": 0}, "pos": [0.0, 0.0],
            "prev": [0.0, 0.0], "heading": 0.0, "prev_heading": 0.0,
            "waypoints": [], "path": [], "cargo": [], "capacity": 30,
            "profit_this_year": 0, "profit_last_year": 0, "bought_day": 0
        }))
        .unwrap();
        let new = BUS_PRICE * BUS_RESALE_PCT / 100;
        assert_eq!(sim.resale(&v), new);
        // Three years on, at double the prices.
        sim.tick = 3 * 365 * crate::sim::TICKS_PER_DAY;
        sim.prices.inflation_bp = 20_000;
        let pct = BUS_RESALE_PCT - 3 * RESALE_PCT_PER_YEAR;
        assert_eq!(sim.resale(&v), 2 * BUS_PRICE * pct / 100);
        // Old enough, it is scrap.
        sim.tick = 50 * 365 * crate::sim::TICKS_PER_DAY;
        assert_eq!(sim.resale(&v), 2 * BUS_PRICE * RESALE_MIN_PCT / 100);
    }

    #[test]
    fn demolition_is_priced_by_what_goes() {
        let w = crate::world::World::flat(1, 1, 0);
        let sim = crate::sim::Sim::new(&w, 0);
        assert_eq!(sim.demolish_cost(4), 800 + 4 * 1_500);
        assert!(sim.demolish_cost(60) > 10 * sim.demolish_cost(4));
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
        let w = crate::world::World::flat_at(1, 1, 0, crate::world::Scale::LEGACY);
        let mut sim = crate::sim::Sim::new(&w, 0);
        sim.prices.inflation_bp = 15_000;
        assert_eq!(sim.price(Price::RoadTile), 540 * 3 / 2);
        assert_eq!(
            sim.price(Price::Vehicle(VehicleKind::Bus)),
            BUS_PRICE * 3 / 2
        );
        let fare = |s: &crate::sim::Sim| s.delivery_pay(Carries::Passengers, 4800, 0);
        let before = fare(&crate::sim::Sim::new(&w, 0));
        // Within a dollar: dollars are rounded after inflating the cents.
        assert!((fare(&sim) - before * 3 / 2).abs() <= 1);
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
        // 40 legacy tiles is 480 m: a 10c boarding fare plus 0.48 km at
        // 1.1c a km times the traffic factor (3 692), $19.6.
        assert_eq!(fare(0, 0), 0);
        assert_eq!(fare(480, 0), 19);
        assert!(fare(480, 30) < fare(480, 5));
        assert!(fare(480, 1000) >= 19 * FARE_MIN_PCT / 100);
        // A tonne of food: $1.50 plus 3c a tonne-km times 3 692 ($111 a km).
        assert_eq!(sim.delivery_pay(Carries::Cargo(Cargo::Food), 120, 0), 14);
        assert_eq!(sim.rate_cents(Carries::Cargo(Cargo::Food)), (150, 11_076));
        // The factor follows time compression, so yearly takings don't move
        // when it is retuned.
        assert_eq!(TRAFFIC_FACTOR, crate::world::TIME_SCALE as i64 * 3 / 13);
        assert_eq!(
            sim.rate_cents(Carries::Passengers),
            (FARE_BASE_CENTS, FARE_MILLS_PER_KM * TRAFFIC_FACTOR / 10)
        );
    }
}

#[cfg(test)]
mod balance {
    use crate::sim::TICKS_PER_DAY;
    use crate::sim::company::Category;
    use crate::world::World;

    /// Runs rivals for years on a few worlds and prints their money. Not a
    /// pass/fail test: `cargo test balance_report -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn balance_report() {
        for (seed, size) in [(0xC0FFEE, 2), (7, 2), (42, 3), (99, 1)] {
            let w = World::generate_with_id(1, seed, size, 1);
            let mut sim = crate::sim::Sim::new(&w, 3);
            for year in 0..8 {
                while sim.date().year < 1951 + year {
                    for _ in 0..TICKS_PER_DAY {
                        sim.step(&w);
                    }
                }
                let row: Vec<String> = sim.companies[1..]
                    .iter()
                    .map(|c| {
                        let buses = sim.vehicles.iter().filter(|v| v.owner == c.id).count();
                        let inc = c.ledger.last_year[Category::Income as usize];
                        let run = c.ledger.last_year[Category::Running as usize];
                        format!(
                            "{}{} b{buses} inc{} run{}",
                            if c.bankrupt { "X" } else { "" },
                            super::fmt_money_short(c.money),
                            super::fmt_money_short(inc),
                            super::fmt_money_short(run),
                        )
                    })
                    .collect();
                println!(
                    "seed {seed:x} {} idx{}: {}",
                    1951 + year,
                    sim.prices.inflation_bp,
                    row.join(" | ")
                );
            }
        }
    }
}
