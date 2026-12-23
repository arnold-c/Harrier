//! Cron schedules, as in a crontab: five fields, minute (0-59), hour
//! (0-23), day of the month (1-31), month (1-12 or jan-dec) and day of
//! the week (0-7 or sun-sat, 0 and 7 both Sunday). A field is `*`, a
//! value, a range `a-b`, any of those with a step (`*/15`, `1-5/2`), or a
//! comma-separated list of them. `@hourly`, `@daily` (`@midnight`),
//! `@weekly`, `@monthly` and `@yearly` (`@annually`) stand for the usual
//! schedules. When both the day of the month and the day of the week are
//! limited, a day matching either is run, as cron does. Times are this
//! computer's local time.

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};

/// A parsed cron schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    text: String,
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    any_day: bool,
    any_weekday: bool,
}

/// Why a schedule could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronError(pub String);

impl fmt::Display for CronError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CronError {}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// One field's range and the names it takes, the first named `first`.
struct Field {
    name: &'static str,
    min: u32,
    max: u32,
    names: &'static [&'static str],
    first: u32,
}

const FIELDS: [Field; 5] = [
    Field {
        name: "minute",
        min: 0,
        max: 59,
        names: &[],
        first: 0,
    },
    Field {
        name: "hour",
        min: 0,
        max: 23,
        names: &[],
        first: 0,
    },
    Field {
        name: "day of the month",
        min: 1,
        max: 31,
        names: &[],
        first: 0,
    },
    Field {
        name: "month",
        min: 1,
        max: 12,
        names: &MONTHS,
        first: 1,
    },
    Field {
        name: "day of the week",
        min: 0,
        max: 7,
        names: &WEEKDAYS,
        first: 0,
    },
];

impl Field {
    fn value(&self, s: &str) -> Result<u32, CronError> {
        let lower = s.to_ascii_lowercase();
        if let Some(i) = self.names.iter().position(|n| *n == lower) {
            return Ok(self.first + i as u32);
        }
        let v: u32 = s
            .parse()
            .map_err(|_| CronError(format!("{s:?} is not a {}", self.name)))?;
        if v < self.min || v > self.max {
            return Err(CronError(format!(
                "{} {v} is outside {}-{}",
                self.name, self.min, self.max
            )));
        }
        Ok(v)
    }

    /// The field's values as bits, and whether it is `*` (with no step).
    fn parse(&self, text: &str) -> Result<(u64, bool), CronError> {
        let mut bits = 0u64;
        for part in text.split(',') {
            let (range, step) = match part.split_once('/') {
                Some((r, s)) => {
                    let step: u32 = s
                        .parse()
                        .ok()
                        .filter(|s| *s > 0)
                        .ok_or_else(|| CronError(format!("{s:?} is not a step")))?;
                    (r, step)
                }
                None => (part, 1),
            };
            let (lo, hi) = match range {
                "*" => (self.min, self.max),
                r => match r.split_once('-') {
                    Some((a, b)) => (self.value(a)?, self.value(b)?),
                    // `5/15` runs from 5 to the end, as cron does.
                    None if step > 1 => (self.value(r)?, self.max),
                    None => {
                        let v = self.value(r)?;
                        (v, v)
                    }
                },
            };
            if lo > hi {
                return Err(CronError(format!("{range:?} runs backwards")));
            }
            for v in (lo..=hi).step_by(step as usize) {
                bits |= 1 << v;
            }
        }
        Ok((bits, text == "*"))
    }
}

impl FromStr for CronSchedule {
    type Err = CronError;

    fn from_str(s: &str) -> Result<Self, CronError> {
        let text = s.trim();
        let expanded = match text.to_ascii_lowercase().as_str() {
            "@hourly" => "0 * * * *",
            "@daily" | "@midnight" => "0 0 * * *",
            "@weekly" => "0 0 * * 0",
            "@monthly" => "0 0 1 * *",
            "@yearly" | "@annually" => "0 0 1 1 *",
            other if other.starts_with('@') => {
                return Err(CronError(format!("{text:?} is not a schedule")));
            }
            _ => text,
        };
        let fields: Vec<&str> = expanded.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(CronError(format!(
                "a schedule has five fields (minute hour day month weekday), not {}",
                fields.len()
            )));
        }
        let parsed = FIELDS
            .iter()
            .zip(&fields)
            .map(|(field, text)| field.parse(text))
            .collect::<Result<Vec<_>, _>>()?;
        let mut weekdays = parsed[4].0;
        // 7 is Sunday too.
        if weekdays & (1 << 7) != 0 {
            weekdays = (weekdays | 1) & !(1 << 7);
        }
        Ok(Self {
            text: text.to_string(),
            minutes: parsed[0].0,
            hours: parsed[1].0,
            days: parsed[2].0,
            months: parsed[3].0,
            weekdays,
            any_day: parsed[2].1,
            any_weekday: parsed[4].1,
        })
    }
}

impl fmt::Display for CronSchedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

fn has(bits: u64, v: u32) -> bool {
    bits & (1 << v) != 0
}

/// How far ahead to look for a run: long enough for 29 February.
const HORIZON_DAYS: i64 = 366 * 9;

impl CronSchedule {
    fn day_matches(&self, date: NaiveDate) -> bool {
        let day = has(self.days, date.day());
        let weekday = has(self.weekdays, date.weekday().num_days_from_sunday());
        match (self.any_day, self.any_weekday) {
            (false, false) => day || weekday,
            _ => day && weekday,
        }
    }

    /// The first local time the schedule runs after `after`, if any
    /// within the next nine years.
    pub fn next_after(&self, after: DateTime<Local>) -> Option<DateTime<Local>> {
        let start = after.naive_local().with_second(0)?.with_nanosecond(0)? + Duration::minutes(1);
        let end = start + Duration::days(HORIZON_DAYS);
        let mut t = start;
        while t < end {
            if !has(self.months, t.month()) {
                t = first_of_next_month(t)?;
            } else if !self.day_matches(t.date()) {
                t = (t.date() + Duration::days(1)).and_hms_opt(0, 0, 0)?;
            } else if !has(self.hours, t.hour()) {
                t = t.with_minute(0)? + Duration::hours(1);
            } else if !has(self.minutes, t.minute()) {
                t += Duration::minutes(1);
            } else {
                // A time skipped when the clocks go forward is passed over.
                match Local.from_local_datetime(&t).earliest() {
                    Some(local) if local > after => return Some(local),
                    _ => t += Duration::minutes(1),
                }
            }
        }
        None
    }
}

fn first_of_next_month(t: NaiveDateTime) -> Option<NaiveDateTime> {
    let (y, m) = if t.month() == 12 {
        (t.year() + 1, 1)
    } else {
        (t.year(), t.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1)?.and_hms_opt(0, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Local> {
        let naive = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
        Local.from_local_datetime(&naive).earliest().unwrap()
    }

    fn next(schedule: &str, after: &str) -> String {
        let s: CronSchedule = schedule.parse().unwrap();
        s.next_after(at(after))
            .unwrap()
            .format("%Y-%m-%d %H:%M")
            .to_string()
    }

    #[test]
    fn finds_the_next_run() {
        assert_eq!(next("0 3 * * *", "2026-03-04 02:00"), "2026-03-04 03:00");
        assert_eq!(next("0 3 * * *", "2026-03-04 03:00"), "2026-03-05 03:00");
        assert_eq!(next("*/15 * * * *", "2026-03-04 10:07"), "2026-03-04 10:15");
        assert_eq!(
            next("30 9 * * mon-fri", "2026-03-06 10:00"),
            "2026-03-09 09:30"
        );
        assert_eq!(next("0 0 1 jan *", "2026-03-04 00:00"), "2027-01-01 00:00");
        assert_eq!(next("0 12 29 2 *", "2026-03-04 00:00"), "2028-02-29 12:00");
        assert_eq!(next("@weekly", "2026-03-04 00:00"), "2026-03-08 00:00");
        assert_eq!(next("0 22 * * 7", "2026-03-04 00:00"), "2026-03-08 22:00");
        assert_eq!(next("5/20 * * * *", "2026-03-04 10:06"), "2026-03-04 10:25");
    }

    #[test]
    fn a_day_of_the_month_or_week_runs_when_both_are_limited() {
        // The 10th, or any Monday: Monday 9 March comes first.
        assert_eq!(next("0 0 10 * mon", "2026-03-04 00:00"), "2026-03-09 00:00");
        assert_eq!(next("0 0 10 * mon", "2026-03-09 00:00"), "2026-03-10 00:00");
    }

    #[test]
    fn refuses_what_is_not_a_schedule() {
        for bad in [
            "",
            "* * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "5-1 * * * *",
            "x * * * *",
            "@sometimes",
        ] {
            assert!(bad.parse::<CronSchedule>().is_err(), "{bad:?}");
        }
        let err = "61 * * * *".parse::<CronSchedule>().unwrap_err();
        assert_eq!(err.to_string(), "minute 61 is outside 0-59");
    }

    /// The forms Settings → Library offers (ui/src/lib/backup-schedule.ts).
    #[test]
    fn reads_every_form_the_settings_offer() {
        for minute in ["*/5", "*/30", "0", "59"] {
            for hour in ["*", "*/2", "*/12", "0", "23"] {
                for day in ["*", "1", "31"] {
                    for month in ["*", "1", "12"] {
                        for weekday in ["*", "1-5", "0,6", "0", "6"] {
                            let s = format!("{minute} {hour} {day} {month} {weekday}");
                            let cron: CronSchedule = s.parse().unwrap();
                            assert!(cron.next_after(at("2026-03-04 00:00")).is_some(), "{s}");
                        }
                    }
                }
            }
        }
        assert_eq!(next("0 3 * * 0,6", "2026-03-04 00:00"), "2026-03-07 03:00");
        assert_eq!(next("15 */6 * * *", "2026-03-04 07:00"), "2026-03-04 12:15");
    }

    #[test]
    fn keeps_its_text() {
        let s: CronSchedule = " 0 3 * * * ".parse().unwrap();
        assert_eq!(s.to_string(), "0 3 * * *");
    }
}
