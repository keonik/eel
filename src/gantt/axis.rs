//! Time axis support, following d3-time and d3-time-format (English locale), which Mermaid uses:
//! the `axisFormat` specifiers, tick intervals with d3's `every` rule, and its choice of
//! automatic ticks. A port of `diagram-gantt`'s `axis.ts`, in UTC (see `dates.rs`).
//!
//! `axisFormat` specifiers (d3-time-format): `%a %A %b %B %c %d %e %f %g %G %H %I %j %L %m %M %p
//! %q %Q %s %S %u %U %V %w %W %x %X %y %Y %Z %%`, with the `-`, `_` and `0` padding flags; any
//! other `%x` prints `x`.

use super::dates::{self, MONTHS, Ms, WEEKDAYS, civil, make_i, start_of_day};

const SECOND: i64 = 1000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
const MONTH: i64 = 30 * DAY;
const YEAR: i64 = 365 * DAY;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TickUnit {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

impl TickUnit {
    pub fn parse(s: &str) -> Option<TickUnit> {
        Some(match s {
            "millisecond" => TickUnit::Millisecond,
            "second" => TickUnit::Second,
            "minute" => TickUnit::Minute,
            "hour" => TickUnit::Hour,
            "day" => TickUnit::Day,
            "week" => TickUnit::Week,
            "month" => TickUnit::Month,
            _ => return None,
        })
    }
}

/// d3's `unit.every(step)`: a calendar, its floor and its offset
#[derive(Clone, Copy)]
struct Cal {
    unit: TickUnit,
    week_start: i64,
    /// 1: the plain interval
    step: i64,
}

fn mod_(a: i64, b: i64) -> i64 {
    a.rem_euclid(b)
}

/// whole `unit`s between two floored times
fn span(start: Ms, end: Ms, unit: i64) -> i64 {
    (end - start).div_euclid(unit)
}

impl Cal {
    fn base_floor(self, t: Ms) -> Option<Ms> {
        let c = civil(t);
        Some(match self.unit {
            TickUnit::Millisecond => t,
            TickUnit::Second => t - t.rem_euclid(SECOND),
            TickUnit::Minute => t - t.rem_euclid(MINUTE),
            TickUnit::Hour => t - t.rem_euclid(HOUR),
            TickUnit::Day => start_of_day(t),
            TickUnit::Week => start_of_day(t) - mod_(c.weekday + 7 - self.week_start, 7) * DAY,
            TickUnit::Month => make_i(c.year, c.month, 1, 0, 0, 0, 0)?,
            TickUnit::Year => make_i(c.year, 0, 1, 0, 0, 0, 0)?,
        })
    }

    fn base_offset(self, t: Ms, n: i64) -> Option<Ms> {
        let c = civil(t);
        match self.unit {
            TickUnit::Millisecond => dates::from_f64(t as f64 + n as f64),
            TickUnit::Second => dates::from_f64(t as f64 + n as f64 * SECOND as f64),
            TickUnit::Minute => dates::from_f64(t as f64 + n as f64 * MINUTE as f64),
            TickUnit::Hour => dates::from_f64(t as f64 + n as f64 * HOUR as f64),
            TickUnit::Day => dates::add_days(t, n),
            TickUnit::Week => dates::add_days(t, n.checked_mul(7)?),
            TickUnit::Month => make_i(c.year, c.month.checked_add(n)?, c.day, c.hours, c.minutes, c.seconds, c.millis),
            TickUnit::Year => make_i(c.year.checked_add(n)?, c.month, c.day, c.hours, c.minutes, c.seconds, c.millis),
        }
    }

    /// the value d3 tests against a step, and how many values it cycles through
    fn field(self, t: Ms) -> Option<i64> {
        let c = civil(t);
        Some(match self.unit {
            TickUnit::Second => c.seconds,
            TickUnit::Minute => c.minutes,
            TickUnit::Hour => c.hours,
            TickUnit::Day => c.day - 1,
            TickUnit::Month => c.month,
            _ => return None,
        })
    }

    fn cycle(self) -> f64 {
        match self.unit {
            TickUnit::Second | TickUnit::Minute => 60.0,
            TickUnit::Hour => 24.0,
            TickUnit::Day => 31.0,
            TickUnit::Month => 12.0,
            _ => f64::INFINITY,
        }
    }

    fn ms(self) -> f64 {
        match self.unit {
            TickUnit::Millisecond => 1.0,
            TickUnit::Second => SECOND as f64,
            TickUnit::Minute => MINUTE as f64,
            TickUnit::Hour => HOUR as f64,
            TickUnit::Day => DAY as f64,
            TickUnit::Week => WEEK as f64,
            // v12's tick estimate (`dayjs.duration({ month: 1 })`): 365 / 12 days
            TickUnit::Month => 365.0 / 12.0 * DAY as f64,
            TickUnit::Year => YEAR as f64,
        }
    }

    fn test(self, t: Ms) -> bool {
        self.field(t).is_some_and(|f| f % self.step == 0)
    }

    fn floor(self, t: Ms) -> Option<Ms> {
        if self.step <= 1 {
            return self.base_floor(t);
        }
        match self.unit {
            TickUnit::Millisecond => Some(t.div_euclid(self.step) * self.step),
            TickUnit::Year => make_i(civil(t).year.div_euclid(self.step) * self.step, 0, 1, 0, 0, 0, 0),
            TickUnit::Week => {
                let base = Cal { step: 1, ..self };
                let d = base.base_floor(t)?;
                let epoch = base.base_floor(0)?;
                base.base_offset(d, -mod_(span(epoch, d, WEEK), self.step))
            }
            _ => {
                let base = Cal { step: 1, ..self };
                let mut d = base.base_floor(t)?;
                while !self.test(d) {
                    d = base.base_floor(d.checked_sub(1)?)?;
                }
                Some(d)
            }
        }
    }

    fn offset(self, t: Ms, n: i64) -> Option<Ms> {
        if self.step <= 1 {
            return self.base_offset(t, n);
        }
        match self.unit {
            TickUnit::Millisecond | TickUnit::Year | TickUnit::Week => Cal { step: 1, ..self }.base_offset(t, n.checked_mul(self.step)?),
            _ => {
                let base = Cal { step: 1, ..self };
                let mut d = t;
                for _ in 0..n.max(0) {
                    loop {
                        d = base.base_offset(d, 1)?;
                        if self.test(d) {
                            break;
                        }
                    }
                }
                Some(d)
            }
        }
    }
}

fn every(unit: TickUnit, step: i64, week_start: i64) -> Cal {
    Cal { unit, week_start, step }
}

/// ticks from `start` to `stop` inclusive, or none when there would be more than `limit`
fn range(cal: Cal, start: Ms, stop: Ms, limit: usize) -> Option<Vec<Ms>> {
    let mut out: Vec<Ms> = Vec::new();
    let Some(mut d) = start.checked_sub(1).and_then(|s| cal.floor(s)).and_then(|d| cal.offset(d, 1)).and_then(|d| cal.floor(d)) else { return Some(out) };
    let mut previous = i64::MIN;
    while d <= stop && d > previous {
        if out.len() >= limit {
            return None;
        }
        previous = d;
        out.push(d);
        match cal.offset(d, 1).and_then(|n| cal.floor(n)) {
            Some(n) => d = n,
            None => break,
        }
    }
    Some(out)
}

fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let mut factor = 1.0;
    if error >= 50f64.sqrt() {
        factor = 10.0;
    } else if error >= 10f64.sqrt() {
        factor = 5.0;
    } else if error >= std::f64::consts::SQRT_2 {
        factor = 2.0;
    }
    10f64.powf(power) * factor
}

const AUTO: [(TickUnit, i64, i64); 18] = [
    (TickUnit::Second, 1, SECOND),
    (TickUnit::Second, 5, 5 * SECOND),
    (TickUnit::Second, 15, 15 * SECOND),
    (TickUnit::Second, 30, 30 * SECOND),
    (TickUnit::Minute, 1, MINUTE),
    (TickUnit::Minute, 5, 5 * MINUTE),
    (TickUnit::Minute, 15, 15 * MINUTE),
    (TickUnit::Minute, 30, 30 * MINUTE),
    (TickUnit::Hour, 1, HOUR),
    (TickUnit::Hour, 3, 3 * HOUR),
    (TickUnit::Hour, 6, 6 * HOUR),
    (TickUnit::Hour, 12, 12 * HOUR),
    (TickUnit::Day, 1, DAY),
    (TickUnit::Day, 2, 2 * DAY),
    (TickUnit::Week, 1, WEEK),
    (TickUnit::Month, 1, MONTH),
    (TickUnit::Month, 3, 3 * MONTH),
    (TickUnit::Year, 1, YEAR),
];

/// about `count` ticks at round times, chosen the way d3's time scale chooses them
pub fn auto_ticks(start: Ms, stop: Ms, count: usize) -> Vec<Ms> {
    let target = (stop - start) as f64 / count as f64;
    let mut i = 0;
    while i < AUTO.len() && AUTO[i].2 as f64 <= target {
        i += 1;
    }
    let cal = if i == AUTO.len() {
        every(TickUnit::Year, tick_step(start as f64 / YEAR as f64, stop as f64 / YEAR as f64, count as f64).max(1.0) as i64, 0)
    } else if i == 0 {
        every(TickUnit::Millisecond, tick_step(start as f64, stop as f64, count as f64).max(1.0) as i64, 0)
    } else {
        let (unit, step, _) = if target / (AUTO[i - 1].2 as f64) < AUTO[i].2 as f64 / target { AUTO[i - 1] } else { AUTO[i] };
        every(unit, step, 0)
    };
    range(cal, start, stop, 4 * count + 8).unwrap_or_default()
}

const WEEK_STARTS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

/// ticks for a `tickInterval` of `step` `unit`s, or none when it asks for more than `limit`
pub fn interval_ticks(step: i64, unit: TickUnit, weekday: &str, start: Ms, stop: Ms, limit: usize) -> Option<Vec<Ms>> {
    let ws = WEEK_STARTS.iter().position(|d| *d == weekday).unwrap_or(0) as i64;
    let cal = every(unit, step, ws);
    if (stop - start) as f64 / ((step as f64).min(cal.cycle()) * cal.ms()) > limit as f64 {
        return None;
    }
    range(cal, start, stop, limit)
}

/// v12's estimate of how many ticks `step` `unit`s makes over the domain, `tickUnitMs` in ms
pub fn unit_ms(unit: TickUnit) -> f64 {
    match unit {
        TickUnit::Millisecond => 1.0,
        TickUnit::Second => 1e3,
        TickUnit::Minute => 6e4,
        TickUnit::Hour => 3.6e6,
        TickUnit::Day => 8.64e7,
        TickUnit::Week => 6.048e8,
        TickUnit::Month => 2.628e9,
        TickUnit::Year => 3.1536e10,
    }
}

fn pad(value: i64, fill: &str, width: usize) -> String {
    let neg = value < 0;
    let digits = value.unsigned_abs().to_string();
    let body = if digits.len() < width { format!("{}{digits}", fill.repeat(width - digits.len())) } else { digits };
    if neg { format!("-{body}") } else { body }
}

fn floored(t: Ms, unit: TickUnit, week_start: i64) -> Ms {
    Cal { unit, week_start, step: 1 }.base_floor(t).unwrap_or(t)
}

/// weeks since the last `week_start` day before the year began (`%U` and `%W`)
fn week_of_year(t: Ms, week_start: i64) -> i64 {
    let year_start = floored(t, TickUnit::Year, 0);
    span(floored(year_start - 1, TickUnit::Week, week_start), floored(t, TickUnit::Week, week_start), WEEK)
}

/// the Thursday that decides which ISO week and ISO year a date belongs to
fn iso_thursday(t: Ms) -> Ms {
    let day = civil(t).weekday;
    let after = day >= 4 || day == 0;
    let mut d = floored(if after { t } else { t - 1 }, TickUnit::Week, 4);
    if !after {
        let cal = Cal { unit: TickUnit::Week, week_start: 4, step: 1 };
        d = cal.base_offset(d, 1).unwrap_or(d);
        d = cal.base_floor(d).unwrap_or(d);
    }
    d
}

fn iso_week_number(t: Ms) -> i64 {
    let thursday = iso_thursday(t);
    let year_start = floored(thursday, TickUnit::Year, 0);
    let first = floored(year_start, TickUnit::Week, 4);
    span(first, thursday, WEEK) + (civil(year_start).weekday == 4) as i64
}

fn directive(c: char, t: Ms, p: &str) -> String {
    let cv = civil(t);
    match c {
        'a' => WEEKDAYS[cv.weekday as usize][..3].to_string(),
        'A' => WEEKDAYS[cv.weekday as usize].to_string(),
        'b' => MONTHS[cv.month as usize][..3].to_string(),
        'B' => MONTHS[cv.month as usize].to_string(),
        'c' => time_format("%x, %X", t),
        'd' | 'e' => pad(cv.day, p, 2),
        'f' => pad(cv.millis, p, 3) + "000",
        'g' => pad(civil(iso_thursday(t)).year % 100, p, 2),
        'G' => pad(civil(iso_thursday(t)).year % 10_000, p, 4),
        'H' => pad(cv.hours, p, 2),
        'I' => pad(if cv.hours % 12 == 0 { 12 } else { cv.hours % 12 }, p, 2),
        'j' => pad(1 + span(floored(t, TickUnit::Year, 0), floored(t, TickUnit::Day, 0), DAY), p, 3),
        'L' => pad(cv.millis, p, 3),
        'm' => pad(cv.month + 1, p, 2),
        'M' => pad(cv.minutes, p, 2),
        'p' => (if cv.hours >= 12 { "PM" } else { "AM" }).into(),
        'q' => (1 + cv.month / 3).to_string(),
        'Q' => t.to_string(),
        's' => t.div_euclid(1000).to_string(),
        'S' => pad(cv.seconds, p, 2),
        'u' => (if cv.weekday == 0 { 7 } else { cv.weekday }).to_string(),
        'U' => pad(week_of_year(t, 0), p, 2),
        'V' => pad(iso_week_number(t), p, 2),
        'w' => cv.weekday.to_string(),
        'W' => pad(week_of_year(t, 1), p, 2),
        'x' => time_format("%-m/%-d/%Y", t),
        'X' => time_format("%-I:%M:%S %p", t),
        'y' => pad(cv.year % 100, p, 2),
        'Y' => pad(cv.year % 10_000, p, 4),
        'Z' => "+0000".into(),
        '%' => "%".into(),
        other => other.to_string(),
    }
}

/// a date with a d3 time format specifier such as `%Y-%m-%d`
pub fn time_format(spec: &str, t: Ms) -> String {
    let u: Vec<char> = spec.chars().collect();
    let mut out = String::with_capacity(spec.len() + 8);
    let mut i = 0;
    while i < u.len() {
        if u[i] != '%' {
            out.push(u[i]);
            i += 1;
            continue;
        }
        i += 1;
        let mut c = u.get(i).copied();
        let fill = match c {
            Some('-') => Some(""),
            Some('_') => Some(" "),
            Some('0') => Some("0"),
            _ => None,
        };
        let fill = match fill {
            Some(f) => {
                i += 1;
                c = u.get(i).copied();
                f
            }
            None => {
                if c == Some('e') {
                    " "
                } else {
                    "0"
                }
            }
        };
        if let Some(c) = c {
            out.push_str(&directive(c, t, fill));
        }
        i += 1;
    }
    out
}
