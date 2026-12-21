//! Small pieces the sankey, packet and block drawings share: text widths from the real font,
//! XML escaping, number writing without the formatting machinery, labels as plain text and the
//! merged `config` a diagram carries.

use std::borrow::Cow;

use serde_json::{Map, Value};

use crate::flow::plain_label;
pub(crate) use super::directive::config_section;
use crate::flowchart::LabelType;
use crate::text::Metrics;

/// text widths from the real font at one size; ASCII is looked up in a table
pub(crate) struct Tm<'a> {
    asc: [f32; 128],
    m: &'a Metrics<'a>,
    size: f32,
}

impl<'a> Tm<'a> {
    pub(crate) fn new(m: &'a Metrics<'a>, size: f32) -> Self {
        let mut asc = [0.0; 128];
        let mut b = [0u8; 4];
        for (i, a) in asc.iter_mut().enumerate().skip(32) {
            *a = m.width((i as u8 as char).encode_utf8(&mut b), size);
        }
        Tm { asc, m, size }
    }

    pub(crate) fn w(&self, s: &str) -> f32 {
        let mut t = 0.0;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), self.size);
            }
        }
        t
    }

    /// the widest line of `s`
    pub(crate) fn wide(&self, s: &str) -> f32 {
        s.split('\n').map(|l| self.w(l)).fold(0.0, f32::max)
    }
}

/// `s` escaped for XML text and attribute values; control characters go
pub(crate) fn esc(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut done = 0;
    for (i, &c) in b.iter().enumerate() {
        let rep = match c {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            0..=8 | 11..=31 => "",
            _ => continue,
        };
        out.push_str(&s[done..i]);
        out.push_str(rep);
        done = i + 1;
    }
    out.push_str(&s[done..]);
}

/// `v` with at most two decimals, trailing zeros dropped; a value that is not finite is 0
pub(crate) fn n2(o: &mut String, v: f64) {
    let v = if v.is_finite() { v.clamp(-1.0e12, 1.0e12) } else { 0.0 };
    let t = (v * 100.0).round() as i64;
    if t < 0 {
        o.push('-');
    }
    let a = t.unsigned_abs();
    let (int, frac) = (a / 100, a % 100);
    let mut buf = [0u8; 24];
    let mut i = buf.len();
    let mut x = int;
    loop {
        i -= 1;
        buf[i] = b'0' + (x % 10) as u8;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    o.push_str(std::str::from_utf8(&buf[i..]).unwrap_or("0"));
    if frac != 0 {
        o.push('.');
        o.push((b'0' + (frac / 10) as u8) as char);
        if frac % 10 != 0 {
            o.push((b'0' + (frac % 10) as u8) as char);
        }
    }
}

/// a label as drawn: entities decoded, `<br>` a line break, other tags gone
pub(crate) fn plain(s: &str) -> Cow<'_, str> {
    if s.contains(['<', '&', '\\']) {
        // a written `\n` is a line break too
        Cow::Owned(plain_label(&s.replace("\\n", "\n"), LabelType::Text))
    } else {
        Cow::Borrowed(s)
    }
}

/// JavaScript's `String(n)` for a finite number
pub(crate) fn js_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() >= 1e21 || v.abs() < 1e-6 {
        let s = format!("{v:e}");
        return match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        };
    }
    format!("{v}")
}

/// `into` with `from` merged in, key by key and deeply, as Mermaid merges its configs
pub(crate) fn merge(into: &mut Map<String, Value>, from: &Map<String, Value>) {
    for (k, v) in from {
        match (into.get_mut(k), v) {
            (Some(Value::Object(a)), Value::Object(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// a config length: a number, or a numeric string as its number; finite and at least `min`
pub(crate) fn length(v: &Value, min: f64) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (n.is_finite() && n >= min).then_some(n)
}

/// the largest length a config may ask for: a drawing past it could not be shown anyway
pub(crate) const MAX_LEN: f64 = 100_000.0;

/// the named references Mermaid reads, in its order (the first twenty are the ones HTML also reads
/// without a `;`)
const NAMED: [(&str, &str); 70] = [
    ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("nbsp", "\u{a0}"), ("shy", "\u{ad}"), ("copy", "©"), ("reg", "®"), ("deg", "°"), ("plusmn", "±"),
    ("times", "×"), ("divide", "÷"), ("middot", "·"), ("sect", "§"), ("para", "¶"), ("pound", "£"), ("yen", "¥"), ("cent", "¢"), ("laquo", "«"), ("raquo", "»"),
    ("apos", "'"), ("trade", "™"), ("bull", "•"), ("hellip", "…"), ("ndash", "–"), ("mdash", "—"), ("lsquo", "‘"), ("rsquo", "’"), ("ldquo", "“"), ("rdquo", "”"),
    ("euro", "€"), ("larr", "←"), ("rarr", "→"), ("uarr", "↑"), ("darr", "↓"), ("harr", "↔"), ("rArr", "⇒"), ("lArr", "⇐"), ("hArr", "⇔"), ("ne", "≠"),
    ("le", "≤"), ("ge", "≥"), ("infin", "∞"), ("check", "✓"), ("hearts", "♥"), ("colon", ":"), ("semi", ";"), ("vert", "|"), ("verbar", "|"), ("lpar", "("),
    ("rpar", ")"), ("lsqb", "["), ("rsqb", "]"), ("lcub", "{"), ("rcub", "}"), ("num", "#"), ("excl", "!"), ("quest", "?"), ("commat", "@"), ("equals", "="),
    ("plus", "+"), ("comma", ","), ("period", "."), ("sol", "/"), ("bsol", "\\"), ("grave", "`"), ("lowbar", "_"), ("percnt", "%"), ("dollar", "$"), ("ast", "*"),
];

fn named(name: &str) -> Option<&'static str> {
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn legacy(name: &str) -> Option<&'static str> {
    NAMED[..20].iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// Mermaid's `entityAt` on text that starts with `&`: the decoded text and the length it
/// replaces, for a reference at the start of `s`
fn entity_at(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'&') {
        return None;
    }
    let semi_at = |from: usize| usize::from(b.get(from) == Some(&b';'));
    if b.get(1) == Some(&b'#') {
        let (hex, from) = if matches!(b.get(2), Some(b'x' | b'X')) { (true, 3) } else { (false, 2) };
        let mut j = from;
        while j < b.len() && (if hex { b[j].is_ascii_hexdigit() } else { b[j].is_ascii_digit() }) {
            j += 1;
        }
        if j > from {
            let code = u64::from_str_radix(&s[from..j], if hex { 16 } else { 10 }).unwrap_or(u64::MAX);
            let ch = u32::try_from(code).ok().filter(|&c| c > 0 && c <= 0x10ffff).and_then(char::from_u32).unwrap_or('\u{fffd}');
            return Some((ch.to_string(), j + semi_at(j)));
        }
        return None;
    }
    if !b.get(1).is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut j = 2;
    while j < b.len() && b[j].is_ascii_alphanumeric() {
        j += 1;
    }
    let name = &s[1..j];
    let semi = b.get(j) == Some(&b';');
    if semi {
        if let Some(v) = named(name) {
            return Some((v.to_string(), j + 1));
        }
    }
    for n in (2..=name.len()).rev() {
        if let Some(v) = legacy(&name[..n]) {
            return Some((v.to_string(), n + 1));
        }
    }
    None
}

/// `#name;` or `#123;` as a label holds it: `&#123;`, `&name;` when Mermaid knows the name, else
/// as written
pub(crate) fn entity_ref(name: &str) -> String {
    if !name.is_empty() && name.bytes().all(|c| c.is_ascii_digit()) {
        return format!("&#{name};");
    }
    let r = format!("&{name};");
    if entity_at(&r).is_some() { r } else { format!("#{name};") }
}

/// the text of a token as Mermaid's parser saw it: each `#name;` entity as `&name;` / `&#123;`
pub(crate) fn cook(s: &str) -> Cow<'_, str> {
    if !s.contains('#') {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 8);
    let mut done = 0;
    let mut i = 0;
    while let Some(p) = s[i..].find('#') {
        let at = i + p;
        let mut j = at + 1;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        if j > at + 1 && b.get(j) == Some(&b';') {
            out.push_str(&s[done..at]);
            out.push_str(&entity_ref(&s[at + 1..j]));
            done = j + 1;
            i = j + 1;
        } else {
            i = at + 1;
        }
    }
    out.push_str(&s[done..]);
    Cow::Owned(out)
}

/// JavaScript's `Number(s)` for a string: blanks trimmed, decimal, `0x`, `0o` and `0b` forms,
/// `Infinity`; NaN for anything else (and for the empty string)
pub(crate) fn js_number(s: &str) -> f64 {
    let t = s.trim_matches(crate::shared::yaml::is_js_space);
    if t.is_empty() {
        return 0.0;
    }
    let lower = t.get(..2).map(str::to_ascii_lowercase);
    match lower.as_deref() {
        Some("0x") => return u128::from_str_radix(&t[2..], 16).map_or(f64::NAN, |v| v as f64),
        Some("0o") => return u128::from_str_radix(&t[2..], 8).map_or(f64::NAN, |v| v as f64),
        Some("0b") => return u128::from_str_radix(&t[2..], 2).map_or(f64::NAN, |v| v as f64),
        _ => {}
    }
    let (neg, body) = match t.as_bytes()[0] {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    if body == "Infinity" {
        return if neg { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let ok = {
        let b = body.as_bytes();
        let mut i = 0;
        let mut digits = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
                digits += 1;
            }
        }
        if digits > 0 && i < b.len() && matches!(b[i], b'e' | b'E') {
            i += 1;
            if i < b.len() && matches!(b[i], b'+' | b'-') {
                i += 1;
            }
            let from = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == from {
                digits = 0;
            }
        }
        digits > 0 && i == b.len()
    };
    if !ok {
        return f64::NAN;
    }
    let v = body.parse::<f64>().unwrap_or(f64::NAN);
    if neg { -v } else { v }
}
