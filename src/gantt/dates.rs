//! The parts of dayjs 1.11 that Mermaid's gantt code relies on, with the plugins it loads
//! (custom parse format, advanced format, ISO week) and the English locale: strict parsing against
//! a format, formatting, and calendar arithmetic. A port of `diagram-gantt`'s `dates.ts`. Quirks
//! are kept, because a date is accepted only when formatting the parsed result gives back the
//! input.
//!
//! Times are milliseconds since the epoch, in UTC: eel has no time zone database, so the
//! "local time" Mermaid uses is UTC here (a browser in another zone draws the same chart, the
//! tick labels of a chart with times shifted by its offset).
//!
//! `dateFormat` tokens that parse (dayjs `customParseFormat`, English): `YYYY` `YY` `Y` `M` `MM`
//! `MMM` `MMMM` `D` `DD` `Do` `H` `HH` `h` `hh` `m` `mm` `s` `ss` `S` `SS` `SSS` `A` `a` `Z` `ZZ`
//! `Q` `x` `X` (the last two only as the whole format), `[literal]`, and the separators
//! `- _ : / . , ( )` and blanks. `w` `ww` (week of year) and the localized `L` `LL` `LT`… never
//! produce a date (as in Mermaid, where the plugin they need is not loaded); `z` is read as the
//! letter `z`. Formatting adds `d dd ddd dddd` `W WW` `GGGG` `k kk` `X x` `Q`.

pub type Ms = i64;
pub const DAY: i64 = 86_400_000;
const WEEK: i64 = 7 * DAY;
/// the largest time a JS `Date` holds
pub const MAX_TIME: i64 = 8_640_000_000_000_000;

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// days since 1970-01-01 of a proleptic Gregorian date (`month` 1 to 12)
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i64, m0: i64) -> i64 {
    match m0 {
        0 | 2 | 4 | 6 | 7 | 9 | 11 => 31,
        3 | 5 | 8 | 10 => 30,
        _ => 28 + is_leap(y) as i64,
    }
}

/// a time's fields
#[derive(Clone, Copy, Debug)]
pub struct Civil {
    pub year: i64,
    /// 0 to 11
    pub month: i64,
    /// 1 to 31
    pub day: i64,
    pub hours: i64,
    pub minutes: i64,
    pub seconds: i64,
    pub millis: i64,
    /// 0 (Sunday) to 6
    pub weekday: i64,
}

pub fn civil(t: Ms) -> Civil {
    let days = t.div_euclid(DAY);
    let rem = t.rem_euclid(DAY);
    let (y, m, d) = civil_from_days(days);
    Civil {
        year: y,
        month: m - 1,
        day: d,
        hours: rem / 3_600_000,
        minutes: rem / 60_000 % 60,
        seconds: rem / 1000 % 60,
        millis: rem % 1000,
        weekday: (days + 4).rem_euclid(7),
    }
}

/// `TimeClip`
fn clip(t: i128) -> Option<Ms> {
    (t.abs() <= MAX_TIME as i128).then_some(t as i64)
}

/// the time of fields that may be out of range (`new Date(y, m, d, h, mi, s, ms)` and
/// `Date.UTC`): a year 0 to 99 is 1900 plus it; every field is truncated and the overflow carries
pub fn make(year: f64, month: f64, day: f64, hours: f64, minutes: f64, seconds: f64, ms: f64) -> Option<Ms> {
    make_with(year, month, day, hours, minutes, seconds, ms, true)
}

/// [`make`], or with `short_years` false, `MakeDay` and `MakeTime` as `Date.parse` uses them
/// (no 1900 for a year 0 to 99)
#[allow(clippy::too_many_arguments)]
pub fn make_with(year: f64, month: f64, day: f64, hours: f64, minutes: f64, seconds: f64, ms: f64, short_years: bool) -> Option<Ms> {
    let args = [year, month, day, hours, minutes, seconds, ms];
    if args.iter().any(|a| !a.is_finite()) {
        return None;
    }
    let t: Vec<f64> = args.iter().map(|a| a.trunc()).collect();
    let mut y = t[0];
    if short_years && (0.0..=99.0).contains(&y) {
        y += 1900.0;
    }
    // far out of range: the result cannot be a valid time
    if t.iter().any(|v| v.abs() > 1e15) {
        return None;
    }
    let ym = y as i128 + (t[1] as i128).div_euclid(12);
    if ym.abs() > 400_000 {
        return None;
    }
    let mn = (t[1] as i128).rem_euclid(12) as i64;
    let days = days_from_civil(ym as i64, mn + 1, 1) as i128 + t[2] as i128 - 1;
    let time = t[3] as i128 * 3_600_000 + t[4] as i128 * 60_000 + t[5] as i128 * 1000 + t[6] as i128;
    clip(days * DAY as i128 + time)
}

/// the time of integer fields as `setFullYear`, `setMonth` and `setDate` make it: no 1900 for a
/// year 0 to 99
pub fn make_i(y: i64, m0: i64, d: i64, h: i64, mi: i64, s: i64, ms: i64) -> Option<Ms> {
    make_with(y as f64, m0 as f64, d as f64, h as f64, mi as f64, s as f64, ms as f64, false)
}

pub fn start_of_day(t: Ms) -> Ms {
    t.div_euclid(DAY) * DAY
}

/// `date.setDate(date.getDate() + days)`: the same time of day
pub fn add_days(t: Ms, days: i64) -> Option<Ms> {
    clip(t as i128 + days as i128 * DAY as i128)
}

pub fn iso_weekday(t: Ms) -> i64 {
    match civil(t).weekday {
        0 => 7,
        d => d,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Ms,
    S,
    Min,
    H,
    D,
    W,
    Month,
    Y,
}

/// JS `Math.round`
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// the month or the year moved, keeping the day of the month unless the new month is shorter
fn set_calendar(t: Ms, months: f64, years: f64) -> Option<Ms> {
    let c = civil(t);
    let (mut y, mut m) = (c.year as f64, c.month as f64);
    if months != 0.0 {
        let total = (m + months).trunc();
        y += (total / 12.0).floor();
        m = total.rem_euclid(12.0);
    }
    if years != 0.0 {
        y = (y + years).trunc();
    }
    if !y.is_finite() || y.abs() > 400_000.0 {
        return None;
    }
    let yi = y as i64;
    // `new Date(year, month + 1, 0)` reads a year 0 to 99 as 19xx
    let dim_year = if (0..=99).contains(&yi) { yi + 1900 } else { yi };
    let day = c.day.min(days_in_month(dim_year, m as i64));
    make_i(yi, m as i64, day, c.hours, c.minutes, c.seconds, c.millis)
}

pub fn add(t: Ms, amount: f64, unit: Unit) -> Option<Ms> {
    match unit {
        Unit::Month => set_calendar(t, amount, 0.0),
        Unit::Y => set_calendar(t, 0.0, amount),
        Unit::D => add_days(t, js_round(amount) as i64),
        Unit::W => add_days(t, js_round(7.0 * amount) as i64),
        Unit::H => from_f64(t as f64 + amount * 3_600_000.0),
        Unit::Min => from_f64(t as f64 + amount * 60_000.0),
        Unit::S => from_f64(t as f64 + amount * 1000.0),
        Unit::Ms => from_f64(t as f64 + amount),
    }
}

/// `new Date(x)`: truncated, and invalid out of range
pub fn from_f64(x: f64) -> Option<Ms> {
    if !x.is_finite() {
        return None;
    }
    let x = x.trunc();
    (x.abs() <= MAX_TIME as f64).then_some(x as i64)
}

fn pad(value: i64, length: usize) -> String {
    let s = value.to_string();
    if s.len() >= length { s } else { format!("{}{s}", "0".repeat(length - s.len())) }
}

fn ordinal(n: i64) -> String {
    let s = ["th", "st", "nd", "rd"];
    let v = n % 100;
    let pick = |i: i64| -> Option<&str> { (0..4).contains(&i).then(|| s[i as usize]) };
    format!("{n}{}", pick((v - 20) % 10).or(pick(v)).unwrap_or(s[0]))
}

fn zone() -> String {
    "+00:00".into()
}

pub fn iso_week(t: Ms) -> i64 {
    let thursday = add_days(t, 4 - iso_weekday(t)).unwrap_or(t);
    let c = civil(thursday);
    // `new Date(year, 0, 1)` reads a year 0 to 99 as 19xx
    let jan1 = make(c.year as f64, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0).unwrap_or(0);
    let weekday = iso_weekday(jan1);
    let first = add_days(jan1, 4 - weekday + if weekday > 4 { 7 } else { 0 }).unwrap_or(jan1);
    let weeks = (thursday - first) as f64 / WEEK as f64;
    let w = if weeks < 0.0 { weeks.ceil() } else { weeks.floor() };
    (if w == 0.0 { 0.0 } else { w }) as i64 + 1
}

pub fn iso_date(t: Ms) -> String {
    let c = civil(t);
    if (1000..=9999).contains(&c.year) {
        format!("{}-{:02}-{:02}", c.year, c.month + 1, c.day)
    } else {
        format!("{}-{:02}-{:02}", pad(c.year, 4), c.month + 1, c.day)
    }
}

fn hours12(h: i64) -> i64 {
    match h % 12 {
        0 => 12,
        x => x,
    }
}

/// the `advanced format` token starting at `u[i]`, as its length
fn advanced_token(u: &[char], i: usize) -> Option<usize> {
    let rest = &u[i..];
    let starts = |s: &str| rest.len() >= s.chars().count() && s.chars().zip(rest).all(|(a, b)| a == *b);
    if rest[0] == '[' {
        // `\[([^\]]+)]`
        let mut j = 1;
        while j < rest.len() && rest[j] != ']' {
            j += 1;
        }
        if j > 1 && j < rest.len() {
            return Some(j + 1);
        }
    }
    for t in ["Q", "wo", "ww", "w", "WW", "W", "zzz", "z", "gggg", "GGGG", "Do", "X", "x"] {
        if starts(t) {
            return Some(t.len());
        }
    }
    if rest[0] == 'k' {
        return Some(if rest.len() > 1 && rest[1] == 'k' { 2 } else { 1 });
    }
    if rest[0] == 'S' {
        return Some(1);
    }
    None
}

/// the `basic format` token starting at `u[i]`
fn basic_token(u: &[char], i: usize) -> Option<usize> {
    let rest = &u[i..];
    let run = |c: char, max: usize| rest.iter().take(max).take_while(|&&x| x == c).count();
    match rest[0] {
        '[' => {
            let mut j = 1;
            while j < rest.len() && rest[j] != ']' {
                j += 1;
            }
            (j > 1 && j < rest.len()).then_some(j + 1)
        }
        'Y' => match run('Y', 4) {
            4 => Some(4),
            n if n >= 2 => Some(2),
            _ => None,
        },
        'M' => Some(run('M', 4)),
        'D' => Some(run('D', 2)),
        'd' => Some(run('d', 4)),
        'H' => Some(run('H', 2)),
        'h' => Some(run('h', 2)),
        'a' | 'A' => Some(1),
        'm' => Some(run('m', 2)),
        's' => Some(run('s', 2)),
        'Z' => Some(run('Z', 2)),
        'S' => (run('S', 3) == 3).then_some(3),
        _ => None,
    }
}

fn basic_value(tok: &str, t: Ms) -> Option<String> {
    let c = civil(t);
    Some(match tok {
        "YY" => c.year.to_string().chars().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect(),
        "YYYY" => pad(c.year, 4),
        "M" => (c.month + 1).to_string(),
        "MM" => pad(c.month + 1, 2),
        "MMM" => MONTHS[c.month as usize][..3].to_string(),
        "MMMM" => MONTHS[c.month as usize].to_string(),
        "D" => c.day.to_string(),
        "DD" => pad(c.day, 2),
        "d" => c.weekday.to_string(),
        "dd" => WEEKDAYS[c.weekday as usize][..2].to_string(),
        "ddd" => WEEKDAYS[c.weekday as usize][..3].to_string(),
        "dddd" => WEEKDAYS[c.weekday as usize].to_string(),
        "H" => c.hours.to_string(),
        "HH" => pad(c.hours, 2),
        "h" => hours12(c.hours).to_string(),
        "hh" => pad(hours12(c.hours), 2),
        "a" => (if c.hours < 12 { "am" } else { "pm" }).into(),
        "A" => (if c.hours < 12 { "AM" } else { "PM" }).into(),
        "m" => c.minutes.to_string(),
        "mm" => pad(c.minutes, 2),
        "s" => c.seconds.to_string(),
        "ss" => pad(c.seconds, 2),
        "SSS" => pad(c.millis, 3),
        "Z" => zone(),
        "ZZ" => zone().replace(':', ""),
        _ => return None,
    })
}

fn advanced_value(tok: &str, t: Ms) -> Option<String> {
    let c = civil(t);
    Some(match tok {
        "Q" => ((c.month + 1 + 2) / 3).to_string(),
        "Do" => format!("[{}]", ordinal(c.day)),
        "GGGG" => civil(add_days(t, 4 - iso_weekday(t)).unwrap_or(t)).year.to_string(),
        "W" => iso_week(t).to_string(),
        "WW" => pad(iso_week(t), 2),
        "k" => (if c.hours == 0 { 24 } else { c.hours }).to_string(),
        "kk" => pad(if c.hours == 0 { 24 } else { c.hours }, 2),
        "X" => t.div_euclid(1000).to_string(),
        "x" => t.to_string(),
        _ => return None,
    })
}

const DEFAULT_FORMAT: &str = "YYYY-MM-DDTHH:mm:ssZ";

/// `dayjs(date).format(template)`; none for the week-of-year and time zone name tokens, which
/// need dayjs plugins Mermaid does not load and so fail there
pub fn format(t: Ms, template: &str) -> Option<String> {
    let s = if template.is_empty() { DEFAULT_FORMAT } else { template };
    if s == "YYYY-MM-DD" {
        return Some(iso_date(t));
    }
    let u: Vec<char> = s.chars().collect();
    // the advanced pass
    let mut adv = String::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < u.len() {
        match advanced_token(&u, i) {
            Some(n) => {
                let tok: String = u[i..i + n].iter().collect();
                if matches!(tok.as_str(), "gggg" | "wo" | "w" | "ww" | "z" | "zzz") {
                    return None;
                }
                match advanced_value(&tok, t) {
                    Some(v) => adv.push_str(&v),
                    None => adv.push_str(&tok),
                }
                i += n;
            }
            None => {
                adv.push(u[i]);
                i += 1;
            }
        }
    }
    // the basic pass
    let u: Vec<char> = adv.chars().collect();
    let mut out = String::with_capacity(adv.len() + 8);
    let mut i = 0;
    while i < u.len() {
        match basic_token(&u, i) {
            Some(n) => {
                let tok: String = u[i..i + n].iter().collect();
                if tok.starts_with('[') {
                    out.push_str(&tok[1..tok.len() - 1]);
                } else {
                    match basic_value(&tok, t) {
                        Some(v) => out.push_str(&v),
                        None => out.push_str(&tok),
                    }
                }
                i += n;
            }
            None => {
                out.push(u[i]);
                i += 1;
            }
        }
    }
    Some(out)
}

#[derive(Default, Clone)]
struct Fields {
    year: Option<f64>,
    month: Option<f64>,
    day: Option<f64>,
    day_given: bool,
    hours: Option<f64>,
    minutes: Option<f64>,
    seconds: Option<f64>,
    millis: Option<f64>,
    week: Option<f64>,
    offset: Option<f64>,
    afternoon: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Re {
    D1,
    D2,
    D3,
    D4,
    D1to2,
    Signed,
    Offset,
    Word,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rd {
    A,
    LowerA,
    Q,
    S1,
    S2,
    S3,
    Seconds,
    Minutes,
    Hours,
    Day2,
    Day,
    Do,
    Week,
    Month,
    MonthShort,
    MonthLong,
    Y,
    Yy,
    Yyyy,
    Offset,
}

fn reader(token: &str) -> Option<(Re, Rd)> {
    Some(match token {
        "A" => (Re::Word, Rd::A),
        "a" => (Re::Word, Rd::LowerA),
        "Q" => (Re::D1, Rd::Q),
        "S" => (Re::D1, Rd::S1),
        "SS" => (Re::D2, Rd::S2),
        "SSS" => (Re::D3, Rd::S3),
        "s" | "ss" => (Re::D1to2, Rd::Seconds),
        "m" | "mm" => (Re::D1to2, Rd::Minutes),
        "H" | "h" | "HH" | "hh" => (Re::D1to2, Rd::Hours),
        "D" => (Re::D1to2, Rd::Day),
        "DD" => (Re::D2, Rd::Day2),
        "Do" => (Re::Word, Rd::Do),
        "w" => (Re::D1to2, Rd::Week),
        "ww" => (Re::D2, Rd::Week),
        "M" => (Re::D1to2, Rd::Month),
        "MM" => (Re::D2, Rd::Month),
        "MMM" => (Re::Word, Rd::MonthShort),
        "MMMM" => (Re::Word, Rd::MonthLong),
        "Y" => (Re::Signed, Rd::Y),
        "YY" => (Re::D2, Rd::Yy),
        "YYYY" => (Re::D4, Rd::Yyyy),
        "Z" | "ZZ" => (Re::Offset, Rd::Offset),
        _ => return None,
    })
}

/// a JS `\s` code unit
fn is_space16(c: u16) -> bool {
    matches!(c, 9..=13 | 32 | 0xa0 | 0x1680 | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff) || (0x2000..=0x200a).contains(&c)
}

fn dig(c: u16) -> bool {
    (b'0' as u16..=b'9' as u16).contains(&c)
}

/// the leftmost match of a reader's regex
fn exec(re: Re, s: &[u16]) -> Option<(usize, usize)> {
    let n = s.len();
    let at = |i: usize| s.get(i).copied();
    for i in 0..n {
        let c = s[i];
        let end = match re {
            Re::D1 => dig(c).then_some(i + 1),
            Re::D2 => (dig(c) && at(i + 1).is_some_and(dig)).then_some(i + 2),
            Re::D3 => (dig(c) && at(i + 1).is_some_and(dig) && at(i + 2).is_some_and(dig)).then_some(i + 3),
            Re::D4 => (0..4).all(|k| at(i + k).is_some_and(dig)).then_some(i + 4),
            Re::D1to2 => dig(c).then(|| if at(i + 1).is_some_and(dig) { i + 2 } else { i + 1 }),
            Re::Signed => {
                let mut j = i;
                if c == b'+' as u16 || c == b'-' as u16 {
                    j += 1;
                }
                let start = j;
                while at(j).is_some_and(dig) {
                    j += 1;
                }
                (j > start).then_some(j)
            }
            Re::Offset => {
                if (c == b'+' as u16 || c == b'-' as u16) && at(i + 1).is_some_and(dig) && at(i + 2).is_some_and(dig) {
                    let mut j = i + 3;
                    if at(j) == Some(b':' as u16) {
                        j += 1;
                    }
                    if at(j).is_some_and(dig) && at(j + 1).is_some_and(dig) {
                        j += 2;
                    }
                    Some(j)
                } else if c == b'Z' as u16 {
                    Some(i + 1)
                } else {
                    None
                }
            }
            Re::Word => {
                let mut j = i;
                while at(j).is_some_and(dig) {
                    j += 1;
                }
                let start = j;
                let sep = |c: u16| matches!(c as u8 as char, '-' | '_' | ':' | '/' | ',' | '(' | ')') && c < 128;
                while at(j).is_some_and(|c| !sep(c) && !is_space16(c) && !dig(c)) {
                    j += 1;
                }
                (j > start).then_some(j)
            }
        };
        if let Some(e) = end {
            return Some((i, e));
        }
    }
    None
}

fn num(s: &[u16]) -> f64 {
    let t = String::from_utf16_lossy(s);
    t.trim_start_matches('+').parse::<f64>().unwrap_or(f64::NAN)
}

fn read(rd: Rd, f: &mut Fields, input: &[u16]) -> bool {
    match rd {
        Rd::A => f.afternoon = Some(input == "PM".encode_utf16().collect::<Vec<_>>().as_slice()),
        Rd::LowerA => f.afternoon = Some(input == "pm".encode_utf16().collect::<Vec<_>>().as_slice()),
        Rd::Q => f.month = Some((num(input) - 1.0) * 3.0 + 1.0),
        Rd::S1 => f.millis = Some(num(input) * 100.0),
        Rd::S2 => f.millis = Some(num(input) * 10.0),
        Rd::S3 => f.millis = Some(num(input)),
        Rd::Seconds => f.seconds = Some(num(input)),
        Rd::Minutes => f.minutes = Some(num(input)),
        Rd::Hours => f.hours = Some(num(input)),
        Rd::Day | Rd::Day2 => f.day = Some(num(input)),
        Rd::Do => {
            let s = String::from_utf16_lossy(input);
            let digits: String = {
                let b = s.as_bytes();
                let st = b.iter().position(u8::is_ascii_digit);
                match st {
                    Some(st) => s[st..].chars().take_while(char::is_ascii_digit).collect(),
                    None => return false,
                }
            };
            // dayjs keeps the digits as a string here, so even "0" counts as a day having been given
            f.day = Some(digits.parse::<f64>().unwrap_or(f64::NAN));
            f.day_given = true;
            for i in 1..=31 {
                if ordinal(i) == s {
                    f.day = Some(i as f64);
                }
            }
        }
        Rd::Week => f.week = Some(num(input)),
        Rd::Month => f.month = Some(num(input)),
        Rd::MonthShort | Rd::MonthLong => {
            let s = String::from_utf16_lossy(input);
            let idx = MONTHS.iter().position(|m| if rd == Rd::MonthShort { m[..3] == *s } else { *m == s });
            let Some(idx) = idx else { return false };
            f.month = Some((idx + 1) as f64);
        }
        Rd::Y => f.year = Some(num(input)),
        Rd::Yy => {
            let v = num(input);
            f.year = Some(v + if v > 68.0 { 1900.0 } else { 2000.0 });
        }
        Rd::Yyyy => f.year = Some(num(input)),
        Rd::Offset => {
            let s = String::from_utf16_lossy(input);
            if s == "Z" {
                f.offset = Some(0.0);
                return true;
            }
            // `([+-]|\d\d)` pieces
            let mut parts: Vec<String> = Vec::new();
            let b = s.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'+' || b[i] == b'-' {
                    parts.push((b[i] as char).to_string());
                    i += 1;
                } else if i + 1 < b.len() && b[i].is_ascii_digit() && b[i + 1].is_ascii_digit() {
                    parts.push(s[i..i + 2].to_string());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let hh: f64 = parts.get(1).and_then(|p| p.parse().ok()).unwrap_or(0.0);
            let mm: f64 = parts.get(2).and_then(|p| p.parse().ok()).unwrap_or(0.0);
            let minutes = hh * 60.0 + mm;
            f.offset = Some(if minutes == 0.0 { 0.0 } else if parts[0] == "+" { -minutes } else { minutes });
        }
    }
    true
}

enum Step {
    Lit(usize),
    Read(Re, Rd),
}

/// `/[Ll]/` outside `[...]` literals: dayjs expands localized tokens through a table the English
/// locale does not have, and fails
fn has_localized(template: &str) -> bool {
    let u: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < u.len() {
        if u[i] == '[' {
            // `\[[^\]]+]`
            let mut j = i + 1;
            while j < u.len() && u[j] != ']' {
                j += 1;
            }
            if j > i + 1 && j < u.len() {
                i = j + 1;
                continue;
            }
        }
        if u[i] == 'L' || u[i] == 'l' {
            return true;
        }
        i += 1;
    }
    false
}

/// `template.match(RE_TOKENS)`, as steps; none when nothing matches or a localized token is used
fn compile(template: &str) -> Option<Vec<Step>> {
    if has_localized(template) {
        return None;
    }
    let u: Vec<char> = template.chars().collect();
    let mut steps = Vec::new();
    let mut any = false;
    let mut i = 0;
    while i < u.len() {
        let c = u[i];
        // `(\[[^[]*\])`: greedy, so up to the last `]` before the next `[`
        if c == '[' {
            let mut j = i + 1;
            while j < u.len() && u[j] != '[' {
                j += 1;
            }
            if let Some(k) = (i + 1..j).rev().find(|&k| u[k] == ']') {
                let lit: String = u[i + 1..k].iter().collect();
                steps.push(Step::Lit(lit.encode_utf16().count()));
                any = true;
                i = k + 1;
                continue;
            }
        }
        // `([-_:/.,()\s]+)`
        let sep = |c: char| matches!(c, '-' | '_' | ':' | '/' | '.' | ',' | '(' | ')') || crate::shared::yaml::is_js_space(c);
        if sep(c) {
            let mut j = i;
            let mut len16 = 0;
            while j < u.len() && sep(u[j]) {
                len16 += u[j].len_utf16();
                j += 1;
            }
            steps.push(Step::Lit(len16));
            any = true;
            i = j;
            continue;
        }
        // `(A|a|Q|YYYY|YY?|ww?|MM?M?M?|Do|DD?|hh?|HH?|mm?|ss?|S{1,3}|z|ZZ?)`
        let run = |ch: char, max: usize| u[i..].iter().take(max).take_while(|&&x| x == ch).count();
        let tok: Option<String> = match c {
            'A' | 'a' | 'Q' => Some(c.to_string()),
            'Y' => Some(if run('Y', 4) == 4 { "YYYY".into() } else if run('Y', 2) == 2 { "YY".into() } else { "Y".into() }),
            'w' => Some("w".repeat(run('w', 2))),
            'M' => Some("M".repeat(run('M', 4))),
            'D' => Some(if u.get(i + 1) == Some(&'o') { "Do".into() } else { "D".repeat(run('D', 2)) }),
            'h' => Some("h".repeat(run('h', 2))),
            'H' => Some("H".repeat(run('H', 2))),
            'm' => Some("m".repeat(run('m', 2))),
            's' => Some("s".repeat(run('s', 2))),
            'S' => Some("S".repeat(run('S', 3))),
            'z' => Some("z".into()),
            'Z' => Some("Z".repeat(run('Z', 2))),
            _ => None,
        };
        match tok {
            Some(t) => {
                any = true;
                i += t.chars().count();
                match reader(&t) {
                    Some((re, rd)) => steps.push(Step::Read(re, rd)),
                    None => steps.push(Step::Lit(t.encode_utf16().count())),
                }
            }
            None => i += 1,
        }
    }
    any.then_some(steps)
}

fn apply_meridiem(f: &mut Fields) {
    let (Some(after), Some(h)) = (f.afternoon, f.hours) else { return };
    if after {
        if h < 12.0 {
            f.hours = Some(h + 12.0);
        }
    } else if h == 12.0 {
        f.hours = Some(0.0);
    }
}

/// `value || fallback`
fn or(value: f64, fallback: f64) -> f64 {
    if value == 0.0 || value.is_nan() { fallback } else { value }
}

fn resolve(mut f: Fields, now: Ms) -> Option<Ms> {
    apply_meridiem(&mut f);
    let n = civil(now);
    let truthy = |v: Option<f64>| v.is_some_and(|x| x != 0.0 && !x.is_nan());
    let mut day = 1.0;
    if f.day_given || truthy(f.day) {
        day = f.day.unwrap_or(f64::NAN);
    } else if !truthy(f.year) && !truthy(f.month) {
        day = n.day as f64;
    }
    let year = or(f.year.unwrap_or(0.0), n.year as f64);
    let mut month = 0.0;
    if !(truthy(f.year) && !truthy(f.month)) {
        month = match f.month {
            Some(m) if m > 0.0 => m - 1.0,
            _ => n.month as f64,
        };
    }
    let hours = f.hours.unwrap_or(0.0);
    let minutes = f.minutes.unwrap_or(0.0);
    let seconds = f.seconds.unwrap_or(0.0);
    let ms = f.millis.unwrap_or(0.0);
    if let Some(off) = f.offset {
        return make(year, month, day, hours, minutes, seconds, ms + off * 60_000.0);
    }
    // applying a week number needs a dayjs plugin Mermaid does not load
    if truthy(f.week) {
        return None;
    }
    make(year, month, day, hours, minutes, seconds, ms)
}

/// `Number(text)` for the text `x` and `X` formats read
fn js_number(s: &str) -> f64 {
    let t = s.trim_matches(crate::shared::yaml::is_js_space);
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if let Some(h) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")).filter(|_| sign > 0.0 && t.as_bytes()[0] != b'+') {
        return i64::from_str_radix(h, 16).map(|v| v as f64).unwrap_or(f64::NAN);
    }
    let ok = !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')) && body.bytes().any(|b| b.is_ascii_digit());
    if !ok {
        return f64::NAN;
    }
    sign * body.parse::<f64>().unwrap_or(f64::NAN)
}

fn loose(input: &str, template: &str, now: Ms) -> Option<Ms> {
    if template == "x" || template == "X" {
        let v = js_number(input) * if template == "X" { 1000.0 } else { 1.0 };
        return from_f64(v);
    }
    let steps = compile(template)?;
    let mut f = Fields::default();
    let mut rest: Vec<u16> = input.encode_utf16().collect();
    let mut start = 0usize;
    for step in &steps {
        match step {
            Step::Lit(n) => start += n,
            Step::Read(re, rd) => {
                let part = rest.get(start..).unwrap_or(&[]);
                let (a, b) = exec(*re, part)?;
                let value: Vec<u16> = part[a..b].to_vec();
                if !read(*rd, &mut f, &value) {
                    return None;
                }
                // dayjs drops the first occurrence of the matched text, wherever it is, and does
                // not move `start`
                if let Some(p) = find16(&rest, &value) {
                    rest.drain(p..p + value.len());
                }
            }
        }
    }
    resolve(f, now)
}

fn find16(hay: &[u16], needle: &[u16]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `dayjs(input, template, true)`: the date, only when formatting it gives the input back
pub fn parse_strict(input: &str, template: &str, now: Ms) -> Option<Ms> {
    let d = loose(input, template, now)?;
    (format(d, template).as_deref() == Some(input)).then_some(d)
}

/// a duration such as `1.5d`, as v12's `parseDuration` reads it
pub fn parse_duration(s: &str) -> Option<(f64, Unit)> {
    let t = s.trim_matches(crate::shared::yaml::is_js_space);
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 {
            i = j;
        }
    }
    let unit = match &t[i..] {
        "M" => Unit::Month,
        "d" => Unit::D,
        "h" => Unit::H,
        "m" => Unit::Min,
        "s" => Unit::S,
        "w" => Unit::W,
        "y" => Unit::Y,
        "ms" => Unit::Ms,
        _ => return None,
    };
    t[..i].parse::<f64>().ok().map(|v| (v, unit))
}

const YEAR_LIMIT: i64 = 10_000;

/// a task start written as a date (not `after …`), read as v12's `getStartDate` reads it: with
/// `dateFormat x` or `X`, digits are milliseconds; then a strict parse against the trimmed
/// format; then the `Date` constructor, which v12 rejects past the year 10000 either way. None
/// is v12's `Invalid date:` error.
pub fn read_start_date(input: &str, template: &str, now: Ms) -> Option<Ms> {
    let s = input.trim_matches(crate::shared::yaml::is_js_space);
    let fmt = template.trim_matches(crate::shared::yaml::is_js_space);
    if (fmt == "x" || fmt == "X") && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        return from_f64(s.parse::<f64>().unwrap_or(f64::NAN));
    }
    if let Some(d) = parse_strict(s, fmt, now) {
        return Some(d);
    }
    let fallback = super::jsdate::parse(s)?;
    let y = civil(fallback).year;
    (-YEAR_LIMIT..=YEAR_LIMIT).contains(&y).then_some(fallback)
}

/// a task end written as a date, read as v12's `getEndDate` reads it: a strict parse against the
/// trimmed format only
pub fn read_end_date(input: &str, template: &str, now: Ms) -> Option<Ms> {
    parse_strict(input.trim_matches(crate::shared::yaml::is_js_space), template.trim_matches(crate::shared::yaml::is_js_space), now)
}
