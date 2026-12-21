//! TOML's four kinds of date and time, as [RFC 3339] writes them: [`Datetime`], made of a
//! [`Date`], a [`Time`], and an [`Offset`].
//!
//! Each type checks its parts when it is made, so a value always names a day, a time, and an
//! offset that exist, and the writer always writes a value that reads back.
//!
//! [RFC 3339]: https://www.rfc-editor.org/rfc/rfc3339

use std::fmt;

/// A date, a time, or both, with or without an offset from UTC, as TOML writes them.
///
/// Its `Display` text is the form the writer gives it: a `T` between the date and the time, `Z`
/// for UTC, and the fraction of a second only when there is one, with no trailing zeros.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{Date, Datetime, Offset, Time};
///
/// let date = Date::new(1979, 5, 27).unwrap();
/// let time = Time::new(7, 32, 0, 500_000_000).unwrap();
/// let offset = Offset::from_minutes(-7 * 60).unwrap();
/// let datetime = Datetime::OffsetDateTime(date, time, offset);
/// assert_eq!(datetime.to_string(), "1979-05-27T07:32:00.5-07:00");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Datetime {
    /// A date and a time with an offset from UTC, such as `1979-05-27T07:32:00Z`.
    OffsetDateTime(Date, Time, Offset),
    /// A date and a time with no offset, such as `1979-05-27T07:32:00`.
    LocalDateTime(Date, Time),
    /// A date, such as `1979-05-27`.
    LocalDate(Date),
    /// A time of day, such as `07:32:00`.
    LocalTime(Time),
}

impl fmt::Display for Datetime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OffsetDateTime(date, time, offset) => write!(f, "{date}T{time}{offset}"),
            Self::LocalDateTime(date, time) => write!(f, "{date}T{time}"),
            Self::LocalDate(date) => write!(f, "{date}"),
            Self::LocalTime(time) => write!(f, "{time}"),
        }
    }
}

/// A day of the proleptic Gregorian calendar from year 0 to year 9999, the years a four-digit
/// TOML date can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    /// Returns the date, or `None` if the year is past 9999, the month isn't from 1 to 12, or the
    /// month has no such day, as February 29 in a year that isn't a leap year.
    #[must_use]
    pub fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        let valid = year <= 9999 && (1..=12).contains(&month);
        (valid && (1..=days_in_month(year, month)).contains(&day)).then_some(Self {
            year,
            month,
            day,
        })
    }

    /// The year, from 0 to 9999.
    #[must_use]
    pub fn year(self) -> u16 {
        self.year
    }

    /// The month, from 1 to 12.
    #[must_use]
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day of the month, from 1.
    #[must_use]
    pub fn day(self) -> u8 {
        self.day
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// The number of days in `month` of `year`, under the Gregorian rule for leap years.
fn days_in_month(year: u16, month: u8) -> u8 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 => 28 + u8::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A time of day, to the nanosecond, with a second of 60 for a leap second, as RFC 3339 allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Time {
    hour: u8,
    minute: u8,
    second: u8,
    nanosecond: u32,
}

impl Time {
    /// Returns the time, or `None` if the hour is past 23, the minute past 59, the second past
    /// 60, or the nanosecond past 999,999,999.
    #[must_use]
    pub fn new(hour: u8, minute: u8, second: u8, nanosecond: u32) -> Option<Self> {
        let valid = hour < 24 && minute < 60 && second <= 60;
        (valid && nanosecond < 1_000_000_000).then_some(Self {
            hour,
            minute,
            second,
            nanosecond,
        })
    }

    /// The hour, from 0 to 23.
    #[must_use]
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// The minute, from 0 to 59.
    #[must_use]
    pub fn minute(self) -> u8 {
        self.minute
    }

    /// The second, from 0 to 60.
    #[must_use]
    pub fn second(self) -> u8 {
        self.second
    }

    /// The fraction of the second, in nanoseconds. A TOML time with more than nine digits after
    /// the point keeps the first nine.
    #[must_use]
    pub fn nanosecond(self) -> u32 {
        self.nanosecond
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = format!("{:09}", self.nanosecond);
        let fraction = digits.trim_end_matches('0');
        let point = if fraction.is_empty() { "" } else { "." };
        write!(
            f,
            "{:02}:{:02}:{:02}{point}{fraction}",
            self.hour, self.minute, self.second
        )
    }
}

/// An offset from UTC: `Z`, or a number of minutes ahead of UTC or behind it.
///
/// `Z` and an offset of 0 minutes, which TOML writes `+00:00`, are different values, as they are
/// in the text. `-00:00` reads as 0 minutes too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Offset {
    /// The minutes ahead of UTC, or `None` for `Z`.
    minutes: Option<i16>,
}

impl Offset {
    /// UTC, which TOML writes `Z`.
    pub const Z: Self = Self { minutes: None };

    /// Returns the offset of `minutes` ahead of UTC, negative for behind it, or `None` if it is
    /// more than 23 hours and 59 minutes either way.
    #[must_use]
    pub fn from_minutes(minutes: i16) -> Option<Self> {
        (-1439..=1439).contains(&minutes).then_some(Self {
            minutes: Some(minutes),
        })
    }

    /// The minutes ahead of UTC, negative for behind it, and 0 for `Z`.
    #[must_use]
    pub fn minutes(self) -> i16 {
        self.minutes.unwrap_or(0)
    }

    /// Whether the offset is `Z`.
    #[must_use]
    pub fn is_z(self) -> bool {
        self.minutes.is_none()
    }
}

impl fmt::Display for Offset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.minutes {
            None => f.write_str("Z"),
            Some(minutes) => {
                let sign = if minutes < 0 { '-' } else { '+' };
                let minutes = minutes.unsigned_abs();
                write!(f, "{sign}{:02}:{:02}", minutes / 60, minutes % 60)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Date, Datetime, Offset, Time};

    #[test]
    fn accepts_each_date_from_year_0_to_9999_and_refuses_the_rest() {
        assert_eq!(Date::new(0, 1, 1).map(Date::year), Some(0));
        assert_eq!(Date::new(9999, 12, 31).map(Date::day), Some(31));
        assert_eq!(Date::new(10_000, 1, 1), None);
        assert_eq!(Date::new(2024, 0, 1), None);
        assert_eq!(Date::new(2024, 13, 1), None);
        assert_eq!(Date::new(2024, 1, 0), None);
        assert_eq!(Date::new(2024, 1, 32), None);
    }

    #[test]
    fn gives_each_month_its_days_with_february_29_only_in_leap_years() {
        assert_eq!(Date::new(2024, 2, 29).map(Date::month), Some(2));
        assert_eq!(Date::new(2000, 2, 29).map(Date::month), Some(2));
        assert_eq!(Date::new(2023, 2, 29), None);
        assert_eq!(Date::new(1900, 2, 29), None);
        assert!(Date::new(2023, 4, 30).is_some());
        assert_eq!(Date::new(2023, 4, 31), None);
        assert!(Date::new(2023, 7, 31).is_some());
    }

    #[test]
    fn accepts_each_time_of_day_with_a_leap_second_and_refuses_the_rest() {
        let time = Time::new(23, 59, 60, 999_999_999).unwrap();
        assert_eq!(
            (time.hour(), time.minute(), time.second(), time.nanosecond()),
            (23, 59, 60, 999_999_999)
        );
        assert_eq!(Time::new(24, 0, 0, 0), None);
        assert_eq!(Time::new(0, 60, 0, 0), None);
        assert_eq!(Time::new(0, 0, 61, 0), None);
        assert_eq!(Time::new(0, 0, 0, 1_000_000_000), None);
    }

    #[test]
    fn accepts_offsets_within_23_hours_and_59_minutes() {
        assert_eq!(Offset::from_minutes(1439).map(Offset::minutes), Some(1439));
        assert_eq!(
            Offset::from_minutes(-1439).map(Offset::minutes),
            Some(-1439)
        );
        assert_eq!(Offset::from_minutes(1440), None);
        assert_eq!(Offset::from_minutes(-1440), None);
        assert_eq!((Offset::Z.minutes(), Offset::Z.is_z()), (0, true));
        assert!(!Offset::from_minutes(0).unwrap().is_z());
        assert_ne!(Offset::Z, Offset::from_minutes(0).unwrap());
    }

    #[test]
    fn writes_each_kind_of_date_and_time_as_rfc_3339_does() {
        let date = Date::new(987, 6, 5).unwrap();
        let time = Time::new(4, 3, 2, 0).unwrap();
        let fraction = Time::new(4, 3, 2, 120_000_000).unwrap();
        let ahead = Offset::from_minutes(5 * 60 + 30).unwrap();
        let behind = Offset::from_minutes(-1).unwrap();
        assert_eq!(
            [
                Datetime::OffsetDateTime(date, time, Offset::Z),
                Datetime::OffsetDateTime(date, fraction, ahead),
                Datetime::OffsetDateTime(date, time, behind),
                Datetime::OffsetDateTime(date, time, Offset::from_minutes(0).unwrap()),
                Datetime::LocalDateTime(date, fraction),
                Datetime::LocalDate(date),
                Datetime::LocalTime(Time::new(0, 0, 0, 1).unwrap()),
            ]
            .map(|datetime| datetime.to_string()),
            [
                "0987-06-05T04:03:02Z",
                "0987-06-05T04:03:02.12+05:30",
                "0987-06-05T04:03:02-00:01",
                "0987-06-05T04:03:02+00:00",
                "0987-06-05T04:03:02.12",
                "0987-06-05",
                "00:00:00.000000001",
            ]
        );
    }
}
