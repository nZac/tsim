//! The game calendar: days counted from 1 January of `START_YEAR`, with real
//! month lengths and leap years.

/// The year every new game starts in.
pub const START_YEAR: i32 = 1950;

const MONTHS: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Date {
    pub year: i32,
    /// 1..=12
    pub month: u32,
    /// 1..=31
    pub day: u32,
}

pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_in_year(year: i32) -> u64 {
    if is_leap(year) { 366 } else { 365 }
}

impl Date {
    /// The date `days` days after 1 January `START_YEAR`.
    pub fn from_day(mut days: u64) -> Self {
        let mut year = START_YEAR;
        while days >= days_in_year(year) {
            days -= days_in_year(year);
            year += 1;
        }
        let mut month = 1;
        while days >= days_in_month(year, month) as u64 {
            days -= days_in_month(year, month) as u64;
            month += 1;
        }
        Date {
            year,
            month,
            day: days as u32 + 1,
        }
    }

    pub fn month_name(&self) -> &'static str {
        MONTHS[self.month as usize - 1]
    }

    /// "15 MAR 1950"
    pub fn label(&self) -> String {
        format!("{} {} {}", self.day, self.month_name(), self.year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_days_through_months_and_leap_years() {
        assert_eq!(
            Date::from_day(0),
            Date {
                year: 1950,
                month: 1,
                day: 1
            }
        );
        assert_eq!(
            Date::from_day(31),
            Date {
                year: 1950,
                month: 2,
                day: 1
            }
        );
        assert_eq!(
            Date::from_day(364),
            Date {
                year: 1950,
                month: 12,
                day: 31
            }
        );
        assert_eq!(
            Date::from_day(365),
            Date {
                year: 1951,
                month: 1,
                day: 1
            }
        );
        // 1952 is a leap year: 29 Feb exists.
        let feb29 = 365 + 365 + 31 + 28;
        assert_eq!(
            Date::from_day(feb29),
            Date {
                year: 1952,
                month: 2,
                day: 29
            }
        );
        assert_eq!(Date::from_day(feb29 + 1).month, 3);
        assert!(!is_leap(1900) && is_leap(2000));
        assert_eq!(Date::from_day(73).label(), "15 MAR 1950");
    }
}
