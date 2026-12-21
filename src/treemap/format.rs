//! `treemap.valueFormat`: d3-format's `format` in its default locale (`,` thousands in groups of
//! three, `.` decimal, `$` currency prefix, U+2212 minus, `NaN`), written out so the output is
//! d3's character for character (`tests/treemap_value_format.rs` checks it against d3-format
//! on `tests/corpus/treemap-value-format.json`). The specifier grammar is d3's:
//! `[[fill]align][sign][symbol][0][width][,][.precision][~][type]`. A specifier d3 rejects
//! falls back to `,`; `$0,0` is `$` and `,`, and any other `$x` passes `x` to d3 and prefixes `$`.
//!
//! The JS number-to-text steps (`toFixed`, `toExponential`, `toPrecision`, `String`) are redone
//! from the exact decimal expansion of the double, so ties round up as JS rounds them.

const MINUS: &str = "−";
const PREFIXES: [&str; 17] = ["y", "z", "a", "f", "p", "n", "µ", "m", "", "k", "M", "G", "T", "P", "E", "Z", "Y"];
/// padding wider than this is cut (JS would throw `Invalid string length` far past it)
const MAX_WIDTH: usize = 1 << 16;

/// the exact significant digits of a finite positive double and its decimal exponent
/// (`x = 0.d0d1d2... * 10^(exp + 1)`, so `exp` is the exponent of the first digit)
fn exact(x: f64) -> (Vec<u8>, i32) {
    let s = format!("{:.800e}", x);
    let (m, e) = s.split_once('e').unwrap();
    let mut digits: Vec<u8> = m.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    while digits.len() > 1 && *digits.last().unwrap() == 0 {
        digits.pop();
    }
    (digits, e.parse().unwrap())
}

/// the shortest digits that read back as `x`, and the exponent of the first
fn shortest(x: f64) -> (Vec<u8>, i32) {
    let s = format!("{:e}", x);
    let (m, e) = s.split_once('e').unwrap();
    (m.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect(), e.parse().unwrap())
}

/// `digits` rounded to `n` significant digits, ties up: the digits (exactly `n`) and whether
/// a carry moved the exponent up by one
fn round_sig(digits: &[u8], n: usize) -> (Vec<u8>, bool) {
    let mut out: Vec<u8> = (0..n).map(|i| digits.get(i).copied().unwrap_or(0)).collect();
    if digits.get(n).copied().unwrap_or(0) >= 5 {
        let mut i = n;
        loop {
            if i == 0 {
                out.insert(0, 1);
                out.pop();
                return (out, true);
            }
            i -= 1;
            if out[i] == 9 {
                out[i] = 0;
            } else {
                out[i] += 1;
                break;
            }
        }
    }
    (out, false)
}

fn digits_str(d: &[u8]) -> String {
    d.iter().map(|&x| (b'0' + x) as char).collect()
}

fn exp_text(e: i32) -> String {
    if e < 0 { format!("e-{}", -e) } else { format!("e+{e}") }
}

/// `x.toExponential(p)` (`p` None: as many digits as it takes)
fn to_exponential(x: f64, p: Option<usize>) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "NaN".into() } else if x < 0.0 { "-Infinity".into() } else { "Infinity".into() };
    }
    if x == 0.0 {
        return match p {
            Some(p) if p > 0 => format!("0.{}e+0", "0".repeat(p)),
            _ => "0e+0".into(),
        };
    }
    let (sign, x) = if x < 0.0 { ("-", -x) } else { ("", x) };
    let (d, e) = match p {
        None => shortest(x),
        Some(p) => {
            let (d, e) = exact(x);
            let (r, carry) = round_sig(&d, p + 1);
            (r, if carry { e + 1 } else { e })
        }
    };
    let m = if d.len() > 1 { format!("{}.{}", d[0], digits_str(&d[1..])) } else { d[0].to_string() };
    format!("{sign}{m}{}", exp_text(e))
}

/// `x.toFixed(f)` for `x >= 0`
fn to_fixed(x: f64, f: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "NaN".into() } else { "Infinity".into() };
    }
    if x >= 1e21 {
        return number_to_string(x);
    }
    let n: String = if x == 0.0 {
        "0".into()
    } else {
        let (d, e) = exact(x);
        let k = e as i64 + 1 + f as i64;
        if k < 0 {
            "0".into()
        } else if k == 0 {
            (if d[0] >= 5 { "1" } else { "0" }).into()
        } else {
            let (r, carry) = round_sig(&d, k as usize);
            let mut s = digits_str(&r);
            if carry {
                s.push('0');
            }
            s
        }
    };
    let n = if n.len() <= f { format!("{}{}", "0".repeat(f + 1 - n.len()), n) } else { n };
    if f == 0 {
        n
    } else {
        let at = n.len() - f;
        format!("{}.{}", &n[..at], &n[at..])
    }
}

/// `x.toPrecision(p)` for `x >= 0`, `p >= 1`
fn to_precision(x: f64, p: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "NaN".into() } else { "Infinity".into() };
    }
    if x == 0.0 {
        return if p > 1 { format!("0.{}", "0".repeat(p - 1)) } else { "0".into() };
    }
    let (d, e0) = exact(x);
    let (r, carry) = round_sig(&d, p);
    let e = if carry { e0 + 1 } else { e0 };
    if e < -6 || e >= p as i32 {
        let m = if p > 1 { format!("{}.{}", r[0], digits_str(&r[1..])) } else { r[0].to_string() };
        return format!("{m}{}", exp_text(e));
    }
    if e >= 0 {
        let e = e as usize;
        if p > e + 1 { format!("{}.{}", digits_str(&r[..e + 1]), digits_str(&r[e + 1..])) } else { digits_str(&r) }
    } else {
        format!("0.{}{}", "0".repeat((-(e + 1)) as usize), digits_str(&r))
    }
}

/// `String(x)`
fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity".into() } else { "Infinity".into() };
    }
    let (sign, x) = if x < 0.0 { ("-", -x) } else { ("", x) };
    let (d, e) = shortest(x);
    let k = d.len() as i32;
    let n = e + 1;
    let ds = digits_str(&d);
    let body = if k <= n && n <= 21 {
        format!("{ds}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &ds[..n as usize], &ds[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{ds}", "0".repeat((-n) as usize))
    } else {
        let m = if k > 1 { format!("{}.{}", &ds[..1], &ds[1..]) } else { ds };
        format!("{m}{}", exp_text(n - 1))
    };
    format!("{sign}{body}")
}

/// `Math.round`
fn js_round(x: f64) -> f64 {
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}

/// `Math.round(x).toString(base)` for a finite `x` (any size)
fn radix_string(x: f64, base: u32) -> String {
    let r = js_round(x);
    if r == 0.0 {
        return "0".into();
    }
    let (neg, a) = if r < 0.0 { (true, -r) } else { (false, r) };
    // a = m * 2^e exactly
    let bits = a.to_bits();
    let ex = ((bits >> 52) & 0x7ff) as i32;
    let (m, e) = if ex == 0 { (bits & ((1 << 52) - 1), -1074) } else { ((bits & ((1 << 52) - 1)) | (1 << 52), ex - 1075) };
    // little-endian base 2^32 limbs of m << e (e >= 0 here: a is an integer; a negative e shifts right)
    let mut limbs: Vec<u32> = vec![];
    let mut v = if e < 0 { m >> (-e).min(63) } else { m };
    while v > 0 {
        limbs.push(v as u32);
        v >>= 32;
    }
    for _ in 0..e.max(0) {
        let mut carry = 0u32;
        for l in limbs.iter_mut() {
            let nc = *l >> 31;
            *l = (*l << 1) | carry;
            carry = nc;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    let mut out = vec![];
    while !limbs.is_empty() {
        let mut rem = 0u64;
        for l in limbs.iter_mut().rev() {
            let cur = (rem << 32) | *l as u64;
            *l = (cur / base as u64) as u32;
            rem = cur % base as u64;
        }
        out.push(std::char::from_digit(rem as u32, base).unwrap());
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
    }
    if neg {
        out.push('-');
    }
    out.iter().rev().collect()
}

/// d3's `formatDecimalParts`: the coefficient digits and the exponent, with `p` significant
/// digits (None: as many as it takes); None for zero and non-finite
fn decimal_parts(x: f64, p: Option<usize>) -> Option<(String, i32)> {
    if !x.is_finite() || x == 0.0 {
        return None;
    }
    let s = to_exponential(x, p.map(|p| p - 1).filter(|_| p != Some(0)));
    let (c, e) = s.split_once('e')?;
    Some((c.replace('.', ""), e.parse().ok()?))
}

fn format_decimal(x: f64) -> String {
    let r = js_round(x);
    if r.abs() >= 1e21 {
        if r.is_infinite() {
            return "∞".into();
        }
        // toLocaleString('en') without its commas: the shortest digits, then zeros
        return number_to_string(r.abs()).split('e').next().map_or_else(String::new, |_| {
            let (d, e) = shortest(r.abs());
            let ds = digits_str(&d);
            format!("{}{ds}{}", if r < 0.0 { "-" } else { "" }, "0".repeat((e + 1) as usize - ds.len()))
        });
    }
    number_to_string(r)
}

fn format_rounded(x: f64, p: usize) -> String {
    let Some((c, e)) = decimal_parts(x, Some(p)) else { return number_to_string(x) };
    if e < 0 {
        return format!("0.{}{c}", "0".repeat((-e - 1) as usize));
    }
    let e = e as usize;
    if c.len() > e + 1 { format!("{}.{}", &c[..e + 1], &c[e + 1..]) } else { format!("{c}{}", "0".repeat(e + 1 - c.len())) }
}

/// returns the digits and, for `s`, the SI exponent
fn format_prefix_auto(x: f64, p: usize) -> (String, Option<i32>) {
    let Some((c, e)) = decimal_parts(x, Some(p)) else { return (to_precision(x, p), None) };
    let pe = (e.div_euclid(3).clamp(-8, 8)) * 3;
    let i = e - pe + 1;
    let n = c.len() as i32;
    let text = if i == n {
        c
    } else if i > n {
        format!("{c}{}", "0".repeat((i - n) as usize))
    } else if i > 0 {
        format!("{}.{}", &c[..i as usize], &c[i as usize..])
    } else {
        let q = (p as i32 + i - 1).max(0) as usize;
        format!("0.{}{}", "0".repeat((-i) as usize), decimal_parts(x, Some(q)).unwrap().0)
    };
    (text, Some(pe))
}

fn format_trim(s: &str) -> String {
    let b = s.as_bytes();
    let (mut i0, mut i1) = (-1i64, 0i64);
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'.' => {
                i0 = i as i64;
                i1 = i as i64;
            }
            b'0' => {
                if i0 == 0 {
                    i0 = i as i64;
                }
                i1 = i as i64;
            }
            c if (b'1'..=b'9').contains(&c) => {
                if i0 > 0 {
                    i0 = 0;
                }
            }
            _ => break,
        }
        i += 1;
    }
    if i0 > 0 { format!("{}{}", &s[..i0 as usize], &s[(i1 + 1) as usize..]) } else { s.to_string() }
}

fn group(value: &str, width: usize) -> String {
    let v: Vec<char> = value.chars().collect();
    let mut i = v.len() as i64;
    let mut t: Vec<String> = vec![];
    let mut g: i64 = 3;
    let mut length: i64 = 0;
    let width = width.min(i64::MAX as usize / 2) as i64;
    while i > 0 && g > 0 {
        if length + g + 1 > width {
            g = (width - length).max(1);
        }
        let start = (i - g).max(0);
        t.push(v[start as usize..i as usize].iter().collect());
        i -= g;
        length += g + 1;
        if length > width {
            break;
        }
        g = 3;
    }
    t.reverse();
    t.join(",")
}

#[derive(Clone, Debug)]
struct Spec {
    fill: char,
    align: char,
    sign: char,
    symbol: Option<char>,
    zero: bool,
    width: Option<usize>,
    comma: bool,
    precision: Option<usize>,
    trim: bool,
    ty: char,
}

struct Cur<'a> {
    c: &'a [char],
    i: usize,
}

impl Cur<'_> {
    fn take(&mut self, set: impl Fn(char) -> bool) -> Option<char> {
        let ch = *self.c.get(self.i)?;
        if set(ch) {
            self.i += 1;
            Some(ch)
        } else {
            None
        }
    }

    fn digits(&mut self) -> String {
        let mut s = String::new();
        while let Some(d) = self.take(|ch| ch.is_ascii_digit()) {
            s.push(d);
        }
        s
    }
}

fn known_type(c: char) -> bool {
    matches!(c, '%' | 'b' | 'c' | 'd' | 'e' | 'f' | 'g' | 'o' | 'p' | 'r' | 's' | 'X' | 'x')
}

/// d3's specifier regex, matched without backtracking trouble: the groups' first characters differ
fn parse_spec(s: &str) -> Option<Spec> {
    let c: Vec<char> = s.chars().collect();
    if c.iter().any(|&ch| ch as u32 > 0xffff) {
        return None;
    }
    let is_align = |ch: char| matches!(ch, '<' | '>' | '=' | '^');
    let not_nl = |ch: char| !matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    // the align group first (with a fill, then without), then none
    let mut tries: Vec<(Option<char>, Option<char>, usize)> = vec![];
    if c.len() >= 2 && is_align(c[1]) && not_nl(c[0]) {
        tries.push((Some(c[0]), Some(c[1]), 2));
    }
    if !c.is_empty() && is_align(c[0]) {
        tries.push((None, Some(c[0]), 1));
    }
    tries.push((None, None, 0));
    for (fill, align, start) in tries {
        let mut cur = Cur { c: &c, i: start };
        let sign = cur.take(|ch| matches!(ch, '+' | '-' | '(' | ' '));
        let symbol = cur.take(|ch| matches!(ch, '$' | '#'));
        let zero = cur.take(|ch| ch == '0').is_some();
        let w = cur.digits();
        let width = if w.is_empty() { None } else { Some(w.parse::<f64>().map_or(MAX_WIDTH, |v| if v > MAX_WIDTH as f64 { MAX_WIDTH } else { v as usize })) };
        let comma = cur.take(|ch| ch == ',').is_some();
        let mut precision = None;
        if cur.c.get(cur.i) == Some(&'.') && cur.c.get(cur.i + 1).is_some_and(|d| d.is_ascii_digit()) {
            cur.i += 1;
            let p = cur.digits();
            precision = Some(p.parse::<f64>().map_or(usize::MAX, |v| if v > 1e9 { 1_000_000_000 } else { v as usize }));
        }
        let trim = cur.take(|ch| ch == '~').is_some();
        let ty = cur.take(|ch| ch.is_ascii_alphabetic() || ch == '%');
        if cur.i != c.len() {
            continue;
        }
        let mut sp = Spec { fill: fill.unwrap_or(' '), align: align.unwrap_or('>'), sign: sign.unwrap_or('-'), symbol, zero, width, comma, precision, trim, ty: ty.unwrap_or('\0') };
        if sp.ty == 'n' {
            sp.comma = true;
            sp.ty = 'g';
        } else if !known_type(sp.ty) {
            sp.precision = Some(sp.precision.unwrap_or(12));
            sp.trim = true;
            sp.ty = 'g';
        }
        if sp.zero || (sp.fill == '0' && sp.align == '=') {
            sp.zero = true;
            sp.fill = '0';
            sp.align = '=';
        }
        return Some(sp);
    }
    None
}

/// A formatter built from a d3 specifier.
#[derive(Clone, Debug)]
pub struct Format {
    spec: Spec,
    p: usize,
    prefix: String,
    suffix: &'static str,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    /// `$` and then another format (the `$x` form)
    Dollar(Box<Format>),
    Comma,
    D3,
}

impl Format {
    /// d3's `format(specifier)`; None for a specifier d3 rejects
    pub fn d3(specifier: &str) -> Option<Format> {
        let spec = parse_spec(specifier)?;
        let p = match spec.precision {
            None => 6,
            Some(p) if matches!(spec.ty, 'g' | 'p' | 'r' | 's') => p.clamp(1, 21),
            Some(p) => p.min(20),
        };
        let mut prefix = String::new();
        if spec.symbol == Some('$') {
            prefix.push('$');
        } else if spec.symbol == Some('#') && matches!(spec.ty, 'b' | 'o' | 'x' | 'X') {
            prefix.push('0');
            prefix.push(spec.ty.to_ascii_lowercase());
        }
        let suffix = if matches!(spec.ty, '%' | 'p') { "%" } else { "" };
        Some(Format { spec, p, prefix, suffix, kind: Kind::D3 })
    }

    /// The formatter for a `treemap.valueFormat` value: `,` for an empty one or one d3 rejects.
    pub fn value_format(value_format: &str) -> Format {
        let comma = || Format::d3(",").unwrap();
        if value_format.is_empty() || value_format == "," {
            return Format { kind: Kind::Comma, ..comma() };
        }
        if value_format == "$0,0" {
            return Format { spec: comma().spec, p: 6, prefix: String::new(), suffix: "", kind: Kind::Dollar(Box::new(Format { kind: Kind::Comma, ..comma() })) };
        }
        if let Some(rest) = value_format.strip_prefix('$') {
            return match Format::d3(rest) {
                Some(f) => Format { spec: f.spec.clone(), p: 6, prefix: String::new(), suffix: "", kind: Kind::Dollar(Box::new(f)) },
                None => Format { kind: Kind::Comma, ..comma() },
            };
        }
        Format::d3(value_format).unwrap_or_else(|| Format { kind: Kind::Comma, ..comma() })
    }

    pub fn format(&self, x: f64) -> String {
        match &self.kind {
            Kind::Dollar(f) => format!("${}", f.format(x)),
            Kind::Comma => {
                if x.fract() == 0.0 && (0.0..1e6).contains(&x) && !(x == 0.0 && x.is_sign_negative()) {
                    let n = x as u64;
                    if n < 1000 {
                        return n.to_string();
                    }
                    return format!("{},{:03}", n / 1000, n % 1000);
                }
                self.d3_format(x)
            }
            Kind::D3 => self.d3_format(x),
        }
    }

    fn d3_format(&self, x: f64) -> String {
        let sp = &self.spec;
        if sp.ty == 'c' {
            let suffix = format!("{}{}", number_to_string(x), self.suffix);
            return pad(sp, &self.prefix, "", &suffix);
        }
        let mut negative = x < 0.0 || (x == 0.0 && x.is_sign_negative());
        let mut value = "NaN".to_string();
        let mut prefix_exp: Option<i32> = None;
        if !x.is_nan() {
            let ax = x.abs();
            let p = self.p;
            value = match sp.ty {
                '%' => to_fixed(ax * 100.0, p),
                'b' => radix_or_inf(ax, 2, false),
                'd' => format_decimal(ax),
                'e' => to_exponential(ax, Some(p)),
                'f' => to_fixed(ax, p),
                'g' => to_precision(ax, p),
                'o' => radix_or_inf(ax, 8, false),
                'p' => format_rounded(ax * 100.0, p),
                'r' => format_rounded(ax, p),
                's' => {
                    let (t, e) = format_prefix_auto(ax, p);
                    prefix_exp = e;
                    t
                }
                'X' => radix_or_inf(ax, 16, true),
                _ => radix_or_inf(ax, 16, false),
            };
        }
        if sp.trim {
            value = format_trim(&value);
        }
        let numeric = js_plus(&value);
        if negative && numeric == Some(0.0) && sp.sign != '+' {
            negative = false;
        }
        let si = if sp.ty == 's' && numeric.is_some_and(|v| !v.is_nan()) && prefix_exp.is_some() { PREFIXES[(8 + prefix_exp.unwrap() / 3) as usize] } else { "" };
        let mut suffix = format!("{si}{}{}", self.suffix, if negative && sp.sign == '(' { ")" } else { "" });
        if matches!(sp.ty, 'd' | 'e' | 'f' | 'g' | 'p' | 'r' | 's' | '%') {
            if let Some(at) = value.find(|c: char| !c.is_ascii_digit()) {
                let rest = &value[at..];
                let tail = if rest.starts_with('.') { format!(".{}", &rest[1..]) } else { rest.to_string() };
                suffix = format!("{tail}{suffix}");
                value.truncate(at);
            }
        }
        let sign = if negative {
            if sp.sign == '(' { "(" } else { MINUS }
        } else if sp.sign == '-' || sp.sign == '(' {
            ""
        } else if sp.sign == '+' {
            "+"
        } else {
            " "
        };
        pad(sp, &format!("{sign}{}", self.prefix), &value, &suffix)
    }
}

fn radix_or_inf(x: f64, base: u32, upper: bool) -> String {
    if x.is_infinite() {
        return if upper { "INFINITY".into() } else { "Infinity".into() };
    }
    let s = radix_string(x, base);
    if upper { s.to_uppercase() } else { s }
}

/// JS's unary plus on one of the strings the formatters write
fn js_plus(s: &str) -> Option<f64> {
    match s {
        "" => Some(0.0),
        "NaN" => Some(f64::NAN),
        "Infinity" => Some(f64::INFINITY),
        _ => Some(s.parse::<f64>().unwrap_or(f64::NAN)),
    }
}

fn pad(sp: &Spec, prefix: &str, digits: &str, suffix: &str) -> String {
    let len16 = |s: &str| s.encode_utf16().count();
    let mut value = if sp.comma && !sp.zero { group(digits, usize::MAX) } else { digits.to_string() };
    let length = len16(prefix) + len16(&value) + len16(suffix);
    let mut padding = match sp.width {
        Some(w) if length < w => sp.fill.to_string().repeat(w - length),
        _ => String::new(),
    };
    if sp.comma && sp.zero {
        let w = if padding.is_empty() { usize::MAX } else { sp.width.unwrap().saturating_sub(len16(suffix)) };
        value = group(&format!("{padding}{value}"), w);
        padding.clear();
    }
    match sp.align {
        '<' => format!("{prefix}{value}{suffix}{padding}"),
        '=' => format!("{prefix}{padding}{value}{suffix}"),
        '^' => {
            let half = padding.chars().count() >> 1;
            let (a, b): (String, String) = (padding.chars().take(half).collect(), padding.chars().skip(half).collect());
            format!("{a}{prefix}{value}{suffix}{b}")
        }
        _ => format!("{padding}{prefix}{value}{suffix}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(spec: &str, x: f64) -> String {
        Format::value_format(spec).format(x)
    }

    #[test]
    fn common_specifiers() {
        assert_eq!(f("", 1234.5), "1,234.5");
        assert_eq!(f("$0,0", 1234.0), "$1,234");
        assert_eq!(f("$.2f", 3.14159), "$3.14");
        assert_eq!(f(".1%", 0.256), "25.6%");
        assert_eq!(f(".2f", 2.5), "2.50");
        assert_eq!(f(".0f", 2.5), "3");
        assert_eq!(f(".3s", 12345.0), "12.3k");
        assert_eq!(f("abc", 5.0), "5");
        assert_eq!(f("$abc", 5.0), "5");
        assert_eq!(f(",", -1234.0), "−1,234");
    }
}
