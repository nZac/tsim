//! Prices and rates. Every number that balances the game lives here so it can be
//! tuned in one place. Money is whole dollars.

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
/// Tiles a stop reaches in each direction for passengers (a 7x7 square).
pub const CATCHMENT: i64 = 3;

/// Buying a bus.
pub const BUS_PRICE: Money = 30_000;
/// Selling a bus returns this share of the price, in percent.
pub const BUS_RESALE_PCT: Money = 60;
/// Yearly running cost of a bus, charged daily.
pub const BUS_RUNNING: Money = 8_000;
pub const BUS_CAPACITY: u32 = 30;
/// Tiles a bus drives per tick (one hour).
pub const BUS_SPEED: f32 = 0.25;
/// Ticks a bus stands at a stop to unload and load.
pub const BUS_DWELL: u32 = 6;

/// Fare paid per passenger on delivery: a base plus a rate per tile, in cents.
pub const FARE_BASE_CENTS: i64 = 200;
pub const FARE_PER_TILE_CENTS: i64 = 50;
/// A trip may take this many days plus one day per this many tiles before the fare falls.
pub const FARE_GRACE_DAYS: u64 = 2;
pub const FARE_TILES_PER_DAY: u64 = 6;
/// Percent of the fare lost per day late, down to `FARE_MIN_PCT`.
pub const FARE_LATE_PCT_PER_DAY: i64 = 4;
pub const FARE_MIN_PCT: i64 = 30;

/// What a passenger pays for a trip of `tiles` (Manhattan distance between the
/// stops) that took `days` days.
pub fn fare(tiles: u32, days: u64) -> Money {
    let full = FARE_BASE_CENTS + FARE_PER_TILE_CENTS * tiles as i64;
    let allowed = FARE_GRACE_DAYS + tiles as u64 / FARE_TILES_PER_DAY;
    let late = days.saturating_sub(allowed) as i64;
    let pct = (100 - late * FARE_LATE_PCT_PER_DAY).max(FARE_MIN_PCT);
    full * pct / 100 / 100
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
    fn money_formats_with_separators() {
        assert_eq!(fmt_money(1_000_000), "$1,000,000");
        assert_eq!(fmt_money(-1234), "-$1,234");
        assert_eq!(fmt_money(0), "$0");
        assert_eq!(fmt_money(999), "$999");
        assert_eq!(fmt_money_short(1_250_000), "$1.2M");
        assert_eq!(fmt_money_short(-35_000), "-$35K");
    }

    #[test]
    fn fares_grow_with_distance_and_fall_when_late() {
        assert_eq!(fare(0, 0), 2);
        assert_eq!(fare(40, 0), 22);
        assert!(fare(40, 30) < fare(40, 5));
        assert!(fare(40, 1000) >= 22 * FARE_MIN_PCT / 100);
    }
}
