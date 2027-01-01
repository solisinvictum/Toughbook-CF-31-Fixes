//! Calendar dates, only as much as the battery needs.

use std::fmt;
use std::io;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl Date {
    pub fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        let leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        (1..=days).contains(&day).then_some(Self { year, month, day })
    }

    /// The local date.
    pub fn today() -> io::Result<Self> {
        // SAFETY: both calls only access the given values, and tm may be all zero.
        let tm = unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut tm).is_null() {
                return Err(io::Error::last_os_error());
            }
            tm
        };
        u16::try_from(tm.tm_year + 1900)
            .ok()
            .and_then(|year| Self::new(year, tm.tm_mon as u8 + 1, tm.tm_mday as u8))
            .ok_or_else(|| io::Error::other("the system date is invalid"))
    }

    /// Format of the Smart Battery specification.
    pub fn from_smart_battery(value: u16) -> Option<Self> {
        Self::new(1980 + (value >> 9), (value >> 5 & 15) as u8, (value & 31) as u8)
    }

    /// Full months from this date to `today`, `None` if it is in the future.
    pub fn months_until(self, today: Self) -> Option<u32> {
        let months = |d: Self| u32::from(d.year) * 12 + u32::from(d.month);
        (self <= today).then(|| months(today) - months(self) - u32::from(today.day < self.day))
    }
}

/// ISO 8601, for the history and for scripts.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl FromStr for Date {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        // Parsing the numbers alone would accept a plus sign.
        if !text.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err(());
        }
        let mut parts = text.splitn(3, '-');
        let mut next = || parts.next().and_then(|p| p.parse::<u16>().ok()).ok_or(());
        let (year, month, day) = (next()?, next()?, next()?);
        let small = |v: u16| u8::try_from(v).map_err(|_| ());
        Self::new(year, small(month)?, small(day)?).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Date {
        text.parse().unwrap()
    }

    #[test]
    fn checks_and_formats() {
        assert_eq!(Date::from_smart_battery(0x58a2), Some(d("2024-05-02")));
        assert_eq!(Date::from_smart_battery(0), None);
        assert_eq!(Date::from_smart_battery(0xffff), None);
        assert_eq!(d("2024-05-02").to_string(), "2024-05-02");
        assert!("2023-02-29".parse::<Date>().is_err());
        assert!("2024-02-29".parse::<Date>().is_ok());
        assert!("2024-02".parse::<Date>().is_err());
        assert!("2024-+5-02".parse::<Date>().is_err());
    }

    #[test]
    fn knows_today() {
        assert!(Date::today().is_ok());
    }

    #[test]
    fn counts_full_months() {
        assert_eq!(d("2024-05-02").months_until(d("2026-12-31")), Some(31));
        assert_eq!(d("2024-05-02").months_until(d("2026-12-01")), Some(30));
        assert_eq!(d("2024-05-02").months_until(d("2024-05-02")), Some(0));
        assert_eq!(d("2024-05-02").months_until(d("2024-05-01")), None);
    }
}
