use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

pub fn browser_local(ts: f64) -> LocalTime {
    let d = js_sys::Date::new(&ts.into());
    LocalTime {
        year: d.get_full_year() as i32,
        month: d.get_month() + 1,
        day: d.get_date(),
        hour: d.get_hours(),
        minute: d.get_minutes(),
    }
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + i64::from(m <= 2)) as i32, m, d)
}

fn valid(ts: f64) -> bool {
    ts.is_finite() && ts > 0.0
}

fn day_of(ts: f64, local: &impl Fn(f64) -> LocalTime) -> i64 {
    let t = local(ts);
    days_from_civil(t.year, t.month, t.day)
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayCount {
    pub label: String,
    pub count: usize,
}

pub fn listening_by_day(
    played: &[f64],
    days: usize,
    now: f64,
    local: impl Fn(f64) -> LocalTime,
) -> Vec<DayCount> {
    let range = if days == 30 { 30 } else { 7 };
    let mut counts: HashMap<i64, usize> = HashMap::new();
    for &ts in played.iter().filter(|t| valid(**t)) {
        *counts.entry(day_of(ts, &local)).or_default() += 1;
    }
    let today = day_of(now, &local);
    (0..range)
        .rev()
        .map(|i| {
            let day = today - i as i64;
            let (_, m, d) = civil_from_days(day);
            DayCount {
                label: format!("{d:02}/{m:02}"),
                count: counts.get(&day).copied().unwrap_or(0),
            }
        })
        .collect()
}

pub fn listening_streak(played: &[f64], now: f64, local: impl Fn(f64) -> LocalTime) -> usize {
    let days: HashSet<i64> = played
        .iter()
        .filter(|t| valid(**t))
        .map(|&t| day_of(t, &local))
        .collect();
    let mut cursor = day_of(now, &local);
    if !days.contains(&cursor) {
        cursor -= 1;
    }
    let mut streak = 0;
    while days.contains(&cursor) {
        streak += 1;
        cursor -= 1;
    }
    streak
}

pub fn format_played_at(ts: f64, now: f64, local: impl Fn(f64) -> LocalTime) -> String {
    if !valid(ts) {
        return String::new();
    }
    let t = local(ts);
    let n = local(now);
    let hhmm = format!("{:02}:{:02}", t.hour, t.minute);
    match days_from_civil(n.year, n.month, n.day) - days_from_civil(t.year, t.month, t.day) {
        0 => format!("hoje às {hhmm}"),
        1 => format!("ontem às {hhmm}"),
        _ if t.year == n.year => format!("{:02}/{:02} às {hhmm}", t.day, t.month),
        _ => format!("{:02}/{:02}/{} às {hhmm}", t.day, t.month, t.year),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 86_400_000.0;

    fn utc(ts: f64) -> LocalTime {
        let secs = (ts / 1000.0).floor() as i64;
        let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
        let rem = secs.rem_euclid(86_400);
        LocalTime {
            year: y,
            month: m,
            day: d,
            hour: (rem / 3600) as u32,
            minute: ((rem % 3600) / 60) as u32,
        }
    }

    fn at(y: i32, m: u32, d: u32, h: f64) -> f64 {
        days_from_civil(y, m, d) as f64 * DAY + h * 3_600_000.0
    }

    #[test]
    fn civil_round_trip() {
        for z in [-1000, 0, 19_000, 20_500, 30_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn by_day_counts_and_labels() {
        let now = at(2026, 11, 18, 15.0);
        let played = [
            at(2026, 11, 18, 1.0),
            at(2026, 11, 18, 2.0),
            at(2026, 11, 16, 9.0),
            at(2026, 10, 1, 9.0),
            f64::NAN,
        ];
        let s = listening_by_day(&played, 7, now, utc);
        assert_eq!(s.len(), 7);
        assert_eq!(
            s[6],
            DayCount {
                label: "18/11".into(),
                count: 2
            }
        );
        assert_eq!(s[4].count, 1);
        assert_eq!(s[0].label, "12/11");
        assert_eq!(s.iter().map(|d| d.count).sum::<usize>(), 3);
        assert_eq!(listening_by_day(&played, 99, now, utc).len(), 7);
        assert_eq!(listening_by_day(&played, 30, now, utc).len(), 30);
    }

    #[test]
    fn streak_ends_today_or_yesterday() {
        let now = at(2026, 11, 18, 15.0);
        let days = [
            at(2026, 11, 17, 1.0),
            at(2026, 11, 16, 1.0),
            at(2026, 11, 14, 1.0),
        ];
        assert_eq!(listening_streak(&days, now, utc), 2);
        assert_eq!(listening_streak(&[at(2026, 11, 15, 1.0)], now, utc), 0);
        assert_eq!(listening_streak(&[], now, utc), 0);
    }

    #[test]
    fn played_at_relative() {
        let now = at(2026, 11, 18, 15.0);
        assert_eq!(
            format_played_at(at(2026, 11, 18, 14.5), now, utc),
            "hoje às 14:30"
        );
        assert_eq!(
            format_played_at(at(2026, 11, 17, 9.0), now, utc),
            "ontem às 09:00"
        );
        assert_eq!(
            format_played_at(at(2026, 11, 7, 8.0), now, utc),
            "07/11 às 08:00"
        );
        assert_eq!(
            format_played_at(at(2025, 1, 2, 8.0), now, utc),
            "02/01/2025 às 08:00"
        );
        assert_eq!(format_played_at(0.0, now, utc), "");
    }
}
