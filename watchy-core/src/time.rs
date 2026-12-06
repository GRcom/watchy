//! Local calendar via the Windows CRT (`_localtime64_s`, `_mktime64`): OS time-zone rules, DST included.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl Date {
    pub fn new(y: i32, m: u32, d: u32) -> Date {
        Date { y, m, d }
    }

    /// "YYYY-MM-DD"
    pub fn parse(s: &str) -> Option<Date> {
        let p: Vec<&str> = s.trim().split('-').collect();
        if p.len() != 3 {
            return None;
        }
        let (y, m, d) = (p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?);
        let dt = Date::new(y, m, d);
        (m >= 1 && m <= 12 && d >= 1 && d <= days_in_month(y, m)).then_some(dt)
    }

    /// Days since 1970-01-01 (proleptic Gregorian, H. Hinnant's algorithm).
    pub fn days(self) -> i64 {
        let y = self.y as i64 - if self.m <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (self.m as i64 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + self.d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }

    pub fn from_days(z: i64) -> Date {
        let z = z + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = (yoe + era * 400) as i32 + if m <= 2 { 1 } else { 0 };
        Date { y, m, d }
    }

    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.days() + n)
    }

    /// 0 = Monday .. 6 = Sunday
    pub fn weekday(self) -> u32 {
        ((self.days() + 3).rem_euclid(7)) as u32
    }

    pub fn dmy(self) -> String {
        format!("{:02}.{:02}.{}", self.d, self.m, self.y)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

#[repr(C)]
#[derive(Default)]
struct Tm {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
}

unsafe extern "C" {
    fn _localtime64_s(tm: *mut Tm, t: *const i64) -> i32;
    fn _mktime64(tm: *mut Tm) -> i64;
}

/// Local wall clock of epoch ms: (date, hour, minute, second).
pub fn local(ms: i64) -> (Date, u32, u32, u32) {
    let t = ms.div_euclid(1000);
    let mut tm = Tm::default();
    unsafe { _localtime64_s(&mut tm, &t) };
    (Date::new(tm.tm_year + 1900, (tm.tm_mon + 1) as u32, tm.tm_mday as u32), tm.tm_hour as u32, tm.tm_min as u32,
     tm.tm_sec as u32)
}

pub fn local_date(ms: i64) -> Date {
    local(ms).0
}

/// Epoch ms of a local wall-clock time (DST resolved by the CRT).
pub fn local_ms(d: Date, h: u32, mi: u32, s: u32) -> i64 {
    let mut tm = Tm { tm_sec: s as i32, tm_min: mi as i32, tm_hour: h as i32, tm_mday: d.d as i32,
                      tm_mon: d.m as i32 - 1, tm_year: d.y - 1900, tm_isdst: -1, ..Default::default() };
    unsafe { _mktime64(&mut tm) * 1000 }
}

pub fn local_midnight(d: Date) -> i64 {
    local_ms(d, 0, 0, 0)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn today() -> Date {
    local_date(now_ms())
}

/// Pieces of [s, e) cut at local midnights: (date, start, end).
pub fn split_days(mut s: i64, e: i64) -> Vec<(Date, i64, i64)> {
    let mut out = Vec::new();
    while s < e {
        let d = local_date(s);
        let mut nxt = local_midnight(d.add_days(1));
        if nxt <= s {
            nxt = s + 1000;
        }
        let cut = e.min(nxt);
        out.push((d, s, cut));
        s = cut;
    }
    out
}

/// Pieces of [s, e) cut at local full hours: (date, hour of the day, length in ms).
pub fn split_hours(mut s: i64, e: i64) -> Vec<(Date, u32, i64)> {
    let mut out = Vec::new();
    while s < e {
        let (d, h, _, _) = local(s);
        let mut nxt = if h >= 23 { local_midnight(d.add_days(1)) } else { local_ms(d, h + 1, 0, 0) };
        if nxt <= s {
            nxt = s + 1000;
        }
        let cut = e.min(nxt);
        out.push((d, h, cut - s));
        s = cut;
    }
    out
}

/// "HH:MM:SS" local
pub fn clock(ms: i64) -> String {
    let (_, h, m, s) = local(ms);
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar() {
        assert_eq!(Date::new(1970, 1, 1).days(), 0);
        assert_eq!(Date::from_days(Date::new(2026, 11, 18).days()), Date::new(2026, 11, 18));
        assert_eq!(Date::new(2026, 2, 28).add_days(1), Date::new(2026, 3, 1));
        assert_eq!(Date::new(2028, 2, 28).add_days(1), Date::new(2028, 2, 29));
        assert_eq!(Date::new(2026, 11, 18).weekday(), 2); // Wednesday
        assert_eq!(Date::parse("2026-11-18"), Some(Date::new(2026, 11, 18)));
        assert_eq!(Date::parse("2026-02-30"), None);
        assert_eq!(Date::new(2026, 1, 5).to_string(), "2026-01-05");
        assert_eq!(Date::new(2026, 1, 5).dmy(), "05.01.2026");
    }

    #[test]
    fn local_time_round_trip_and_split() {
        let d = Date::new(2026, 11, 18);
        let t = local_ms(d, 23, 30, 0);
        assert_eq!(local(t), (d, 23, 30, 0));
        assert_eq!(local_date(local_midnight(d)), d);
        assert_eq!(local_date(local_midnight(d) - 1), d.add_days(-1));
        let parts = split_days(t, local_ms(d.add_days(1), 0, 45, 0));
        assert_eq!(parts.iter().map(|p| (p.0, p.2 - p.1)).collect::<Vec<_>>(),
                   vec![(d, 1_800_000), (d.add_days(1), 2_700_000)]);
        assert!(split_days(t, t).is_empty());
        let hours = split_hours(local_ms(d, 10, 30, 0), local_ms(d, 12, 15, 0));
        assert_eq!(hours, vec![(d, 10, 1_800_000), (d, 11, 3_600_000), (d, 12, 900_000)]);
        assert_eq!(split_hours(t, local_ms(d.add_days(1), 0, 10, 0)), vec![(d, 23, 1_800_000), (d.add_days(1), 0, 600_000)]);
    }
}
