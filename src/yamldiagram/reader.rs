//! The YAML reader of the YAML diagram: a port of Mermaid 13's tree-mode `YamlReader`
//! (`core/src/preprocess/yaml.ts`) with the `&anchor` / `*alias` and duplicate-key support of
//! `diagram-json`'s `yaml-reader/reader.ts` (`tree: true, anchors: true, duplicateKeys: true`).
//! It follows js-yaml's JSON schema: block and flow collections, quoted and plain scalars, block
//! scalars. Mermaid goes on reading after an error to give an editor a partial tree; a diagram
//! with any error is rejected whole, so this reader stops at the first one. Offsets are in
//! `char`s of the text it reads.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub type R<T> = Result<T, String>;

const MAX_DEPTH: usize = 64;
const NO_ANCHORS: &str = "tags, anchors and aliases (`!`, `&`, `*`) are not supported";
const DUP_ANCHOR: &str = "duplication of an anchor property";
const ALIAS_PROPS: &str = "alias node should not have any properties";
const END_EXPECTED: &str = "end of the stream or a document separator is expected";

pub(crate) fn is_js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}') || ('\u{2000}'..='\u{200a}').contains(&c)
}

fn is_sob(c: Option<char>) -> bool {
    matches!(c, Some(' ' | '\t' | '\n' | '\r'))
}

fn is_seq_item(l: &[char]) -> bool {
    l == ['-'] || (l.len() >= 2 && l[0] == '-' && l[1] == ' ')
}

fn leading(s: &[char]) -> usize {
    s.iter().take_while(|c| is_js_space(**c)).count()
}

fn trim(s: &[char]) -> &[char] {
    let a = leading(s);
    let mut b = s.len();
    while b > a && is_js_space(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

fn trim_end(s: &[char]) -> &[char] {
    let mut b = s.len();
    while b > 0 && is_js_space(s[b - 1]) {
        b -= 1;
    }
    &s[..b]
}

fn string(s: &[char]) -> String {
    s.iter().collect()
}

fn lf(text: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == '\r' {
            out.push('\n');
            if text.get(i + 1) == Some(&'\n') {
                i += 1;
            }
        } else {
            out.push(text[i]);
        }
        i += 1;
    }
    out
}

/// `key: rest` at the start of a line: the raw key length (in chars) and where the value starts.
fn split_key(line: &[char]) -> Option<(usize, usize)> {
    let first = *line.first()?;
    let (end, colon);
    if first == '"' || first == '\'' {
        let mut i = 1;
        loop {
            if i >= line.len() {
                return None;
            }
            let c = line[i];
            if first == '"' && c == '\\' {
                i += 2;
            } else if c == first {
                if first == '"' || line.get(i + 1) != Some(&'\'') {
                    break;
                }
                i += 2;
            } else {
                i += 1;
            }
        }
        end = i + 1;
        let mut co = end;
        while is_sob(line.get(co).copied()) {
            co += 1;
        }
        if line.get(co) != Some(&':') {
            return None;
        }
        colon = co;
    } else {
        let indicator = first == '-' || first == '?' || first == ':';
        if !indicator && (is_js_space(first) || "#:,[]{}&*!|>'\"%@`".contains(first)) {
            return None;
        }
        if indicator && (line.len() < 2 || is_sob(Some(line[1])) || line[1] == ':' || line[1] == '#') {
            return None;
        }
        let mut co = 1;
        while co < line.len() {
            let c = line[co];
            if c == ':' && (co + 1 >= line.len() || is_sob(Some(line[co + 1]))) {
                break;
            }
            if c == '#' && is_sob(Some(line[co - 1])) {
                return None;
            }
            co += 1;
        }
        if line.get(co) != Some(&':') {
            return None;
        }
        colon = co;
        let mut e = colon;
        while e > 0 && is_sob(Some(line[e - 1])) {
            e -= 1;
        }
        end = e;
    }
    let mut length = colon + 1;
    if length < line.len() && !is_sob(Some(line[length])) {
        return None;
    }
    while is_sob(line.get(length).copied()) {
        length += 1;
    }
    Some((end, length))
}

fn fold(raw: &[char]) -> Vec<char> {
    let text = lf(raw);
    if !text.contains(&'\n') {
        return text;
    }
    let lines: Vec<&[char]> = text.split(|c| *c == '\n').collect();
    let last = lines.len() - 1;
    let mut parts: Vec<Vec<char>> = vec![];
    for (i, line) in lines.iter().enumerate() {
        let mut from = 0;
        let mut to = line.len();
        if i > 0 {
            while from < to && (line[from] == ' ' || line[from] == '\t') {
                from += 1;
            }
        }
        if i < last {
            while to > from && (line[to - 1] == ' ' || line[to - 1] == '\t') {
                to -= 1;
            }
        }
        parts.push(line[from..to].to_vec());
    }
    // join with \n, then runs of \n: one becomes a space, n become n-1 line feeds
    let mut joined: Vec<char> = vec![];
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            joined.push('\n');
        }
        joined.extend(p);
    }
    let mut out = vec![];
    let mut i = 0;
    while i < joined.len() {
        if joined[i] == '\n' {
            let mut j = i;
            while j < joined.len() && joined[j] == '\n' {
                j += 1;
            }
            if j - i == 1 {
                out.push(' ');
            } else {
                out.extend(std::iter::repeat_n('\n', j - i - 1));
            }
            i = j;
        } else {
            out.push(joined[i]);
            i += 1;
        }
    }
    out
}

fn strip_comment(s: &[char]) -> &[char] {
    let mut quote = None;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if let Some(q) = quote {
            if c == '\\' && q == '"' {
                i += 1;
            } else if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == '#' && (i == 0 || s[i - 1] == ' ' || s[i - 1] == '\t') {
            return &s[..i];
        }
        i += 1;
    }
    s
}

fn mapping_indicator(s: &[char], value: bool) -> Option<usize> {
    let first = s.first().copied();
    if value && matches!(first, Some('"' | '\'' | '{' | '[')) {
        return None;
    }
    (0..s.len()).find(|&i| s[i] == ':' && (i + 1 == s.len() || is_sob(Some(s[i + 1]))))
}

fn non_printable(src: &[char], start: usize, end: usize) -> Option<usize> {
    let mut i = start;
    while i < end {
        let c = src[i] as u32;
        if c < 0x20 {
            if c != 9 && c != 10 && c != 13 {
                return Some(i);
            }
        } else if (0x7f..=0x9f).contains(&c) {
            if c != 0x85 {
                return Some(i);
            }
        } else if c == 0xfffe || c == 0xffff {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// the offset after the quoted value opening at `at`, or None when it is not closed before `limit`
fn quoted_end(s: &[char], at: usize, limit: usize) -> Option<usize> {
    let q = s[at];
    let mut i = at + 1;
    while i < limit {
        if q == '"' && s[i] == '\\' {
            i += 1;
        } else if s[i] == q && q == '\'' && s.get(i + 1) == Some(&q) {
            i += 1;
        } else if s[i] == q {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn plain_number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let unsigned = if matches!(b.first(), Some(b'-' | b'+')) { &s[1..] } else { s };
    let neg = s.starts_with('-');
    let ub = unsigned.as_bytes();
    if ub.is_empty() {
        return None;
    }
    // int
    let is_int = unsigned == "0" || (ub[0] != b'0' && ub.iter().all(|c| c.is_ascii_digit()));
    // float: (digits+ (. digits*)? | . digits+) ([eE][-+]?digits+)?
    let is_float = {
        let mut i = 0;
        let mut ok = false;
        if i < ub.len() && ub[i].is_ascii_digit() {
            while i < ub.len() && ub[i].is_ascii_digit() {
                i += 1;
            }
            if i < ub.len() && ub[i] == b'.' {
                i += 1;
                while i < ub.len() && ub[i].is_ascii_digit() {
                    i += 1;
                }
            }
            ok = true;
        } else if i + 1 < ub.len() && ub[i] == b'.' && ub[i + 1].is_ascii_digit() {
            i += 1;
            while i < ub.len() && ub[i].is_ascii_digit() {
                i += 1;
            }
            ok = true;
        }
        if ok && i < ub.len() && (ub[i] == b'e' || ub[i] == b'E') {
            i += 1;
            if i < ub.len() && (ub[i] == b'-' || ub[i] == b'+') {
                i += 1;
            }
            let d = i;
            while i < ub.len() && ub[i].is_ascii_digit() {
                i += 1;
            }
            ok = i > d;
        }
        ok && i == ub.len()
    };
    if is_int || is_float {
        return s.parse::<f64>().ok().or_else(|| unsigned.parse::<f64>().ok().map(|v| if neg { -v } else { v }));
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = unsigned.strip_prefix(prefix) {
            if !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)) {
                let v = u128::from_str_radix(digits, radix).ok()? as f64;
                return Some(if neg { -v } else { v });
            }
        }
    }
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") {
        return Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    if matches!(s, ".nan" | ".NaN" | ".NAN") {
        return Some(f64::NAN);
    }
    None
}

fn unescape_double(body: &[char]) -> R<String> {
    let has_bs = body.contains(&'\\');
    if !has_bs {
        return Ok(string(&fold(body)));
    }
    // `\` + line break: line continuation
    let l = lf(body);
    let mut tmp = vec![];
    let mut i = 0;
    while i < l.len() {
        if l[i] == '\\' && l.get(i + 1) == Some(&'\n') {
            i += 2;
            while i < l.len() && (l[i] == ' ' || l[i] == '\t') {
                i += 1;
            }
        } else {
            tmp.push(l[i]);
            i += 1;
        }
    }
    let s = fold(&tmp);
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let ch = s[i];
        if ch != '\\' {
            out.push(ch);
            i += 1;
            continue;
        }
        i += 1;
        let e = s.get(i).copied().unwrap_or('\0');
        let hexlen = match e {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        if hexlen > 0 {
            let hex: String = s[(i + 1).min(s.len())..(i + 1 + hexlen).min(s.len())].iter().collect();
            let code = if hex.len() == hexlen && hex.chars().all(|c| c.is_ascii_hexdigit()) { u32::from_str_radix(&hex, 16).ok() } else { None };
            match code {
                Some(c) if c <= 0x10ffff => out.push(char::from_u32(c).unwrap_or('\u{fffd}')),
                _ => return Err("invalid escape sequence in a double quoted value".into()),
            }
            i += hexlen + 1;
        } else {
            out.push(match e {
                '0' => '\0',
                'a' => '\x07',
                'b' => '\x08',
                't' => '\t',
                'n' => '\n',
                'v' => '\x0b',
                'f' => '\x0c',
                'r' => '\r',
                'e' => '\x1b',
                ' ' => ' ',
                '"' => '"',
                '/' => '/',
                '\\' => '\\',
                'N' => '\u{85}',
                '_' => '\u{a0}',
                'L' => '\u{2028}',
                'P' => '\u{2029}',
                _ => return Err("unknown escape sequence in a double quoted value".into()),
            });
            i += 1;
        }
    }
    Ok(out)
}

fn is_flow_indicator(c: char) -> bool {
    matches!(c, ',' | '[' | ']' | '{' | '}')
}
fn is_block_header(s: &[char]) -> bool {
    // /^[|>][-+0-9]*\s*(?:#.*)?$/
    if !matches!(s.first(), Some('|' | '>')) {
        return false;
    }
    let mut i = 1;
    while i < s.len() && (s[i] == '-' || s[i] == '+' || s[i].is_ascii_digit()) {
        i += 1;
    }
    while i < s.len() && is_js_space(s[i]) {
        i += 1;
    }
    i >= s.len() || s[i] == '#'
}

/// a scalar as the reader reads it
#[derive(Debug, Clone, PartialEq)]
pub enum Scalar {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Single,
    Double,
    Literal,
    Folded,
}

#[derive(Debug, Clone)]
pub struct Pair {
    pub key: String,
    pub key_start: usize,
    pub key_end: usize,
    pub value: usize,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Scalar { value: Scalar, style: Style },
    Seq(Vec<usize>),
    Map(Vec<Pair>),
    /// `*name`; `target` is the node the anchor named
    Alias { name: String, target: usize },
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

/// a value as the reader reads it: what a mapping key is made from (`String(key)` in JS), and
/// what an alias stands for. A collection is shared, so an alias to itself is a cycle.
#[derive(Debug, Clone)]
enum Val {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Rc<RefCell<Vec<Val>>>),
    Map,
}

/// JavaScript `String(number)`
pub fn js_num(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f == 0.0 {
        return "0".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let neg = f < 0.0;
    let e = format!("{:e}", f.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exp + 1;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if n - 1 >= 0 { '+' } else { '-' });
        out.push_str(&(n - 1).abs().to_string());
    }
    out
}

/// `String(value)` of a mapping key, bounded on cycles and shared collections as Mermaid's
/// `keyString` is
fn key_string(v: &Val, seen: &mut HashSet<*const RefCell<Vec<Val>>>) -> String {
    match v {
        Val::Null => "null".into(),
        Val::Bool(b) => b.to_string(),
        Val::Num(f) => js_num(*f),
        Val::Str(s) => s.clone(),
        Val::Map => "[object Object]".into(),
        Val::Arr(a) => {
            if !seen.insert(Rc::as_ptr(a)) {
                return String::new();
            }
            let items = a.borrow().clone();
            items.iter().map(|x| key_string(x, seen)).collect::<Vec<_>>().join(",")
        }
    }
}

struct Anchor {
    name: String,
    end: usize,
}

pub struct Reader {
    src: Vec<char>,
    start: usize,
    end: usize,
    lines: Vec<Vec<char>>,
    at: Vec<usize>,
    raw: Vec<usize>,
    i: usize,
    pub nodes: Vec<Node>,
    node: Option<usize>,
    anchors: HashMap<String, (Val, usize)>,
    pending: Option<Anchor>,
}

/// what the reader read: its nodes and the root's index
pub struct Tree {
    pub nodes: Vec<Node>,
    pub root: Option<usize>,
    pub src: Vec<char>,
}

impl Reader {
    fn new(text: &str, indent: &str) -> Reader {
        let src: Vec<char> = text.chars().collect();
        let end = src.len();
        let indent: Vec<char> = indent.chars().collect();
        let mut lines = vec![];
        let mut at = vec![];
        let mut raw = vec![];
        let mut pos = 0;
        loop {
            let mut e = pos;
            while e < end && src[e] != '\n' && src[e] != '\r' {
                e += 1;
            }
            let mut line: Vec<char> = src[pos..e].to_vec();
            let mut off = pos;
            if !indent.is_empty() && line.starts_with(&indent) {
                line.drain(..indent.len());
                off += indent.len();
            }
            lines.push(line);
            at.push(off);
            raw.push(pos);
            if e >= end {
                break;
            }
            pos = e + if src[e] == '\r' && src.get(e + 1) == Some(&'\n') { 2 } else { 1 };
        }
        Reader { src, start: 0, end, lines, at, raw, i: 0, nodes: Vec::new(), node: None, anchors: HashMap::new(), pending: None }
    }

    fn line(&self, i: usize) -> &[char] {
        self.lines.get(i).map_or(&[], |l| l.as_slice())
    }

    fn push(&mut self, kind: Kind, start: usize, end: usize) -> usize {
        self.nodes.push(Node { kind, start, end });
        self.nodes.len() - 1
    }

    /// the node of the value just read (an empty `null` at `at` if there is none)
    fn take(&mut self, at: usize) -> usize {
        match self.node.take() {
            Some(n) => n,
            None => self.push(Kind::Scalar { value: Scalar::Null, style: Style::Plain }, at, at),
        }
    }

    fn leaf(&mut self, value: &Val, start: usize, end: usize, style: Style) {
        let sc = match value {
            Val::Bool(b) => Scalar::Bool(*b),
            Val::Num(f) => Scalar::Num(*f),
            Val::Str(s) => Scalar::Str(s.clone()),
            _ => Scalar::Null,
        };
        let n = self.push(Kind::Scalar { value: sc, style }, start, end);
        self.node = Some(n);
        if let Some(p) = self.pending.take() {
            self.save_anchor(&p.name, value.clone(), n);
        }
    }

    /// a scalar node without taking the pending anchor (an empty value with an anchor)
    fn leaf_plain(&mut self, value: Scalar, start: usize, end: usize, style: Style) -> usize {
        let n = self.push(Kind::Scalar { value, style }, start, end);
        self.node = Some(n);
        n
    }

    fn save_anchor(&mut self, name: &str, value: Val, node: usize) {
        if matches!(self.nodes[node].kind, Kind::Alias { .. }) {
            return;
        }
        self.anchors.insert(name.to_string(), (value, node));
    }

    fn skip_blank(&mut self) {
        while self.i < self.lines.len() {
            let l = &self.lines[self.i];
            let t = trim(l);
            if !t.is_empty() && t[0] != '#' && trim_end(l) != ['-', '-', '-'] {
                break;
            }
            self.i += 1;
        }
    }

    fn indent(&self, root: bool) -> R<usize> {
        let line = self.line(self.i);
        let mut k = 0;
        while line.get(k) == Some(&' ') {
            k += 1;
        }
        if line.get(k) == Some(&'\t') {
            let text = &line[leading(line)..];
            if root && !is_seq_item(text) && split_key(text).is_none() && !is_block_header(text) {
                return Ok(leading(line));
            }
            return Err("tabs are not allowed for indentation".into());
        }
        Ok(k)
    }

    /// the index of the line that holds `offset`
    fn line_of(&self, offset: usize, from: usize) -> usize {
        let mut i = from;
        while i + 1 < self.raw.len() && self.raw[i + 1] <= offset {
            i += 1;
        }
        i
    }

    fn line_end(&self, pos: usize) -> usize {
        let mut e = pos;
        while e < self.src.len() && self.src[e] != '\n' && self.src[e] != '\r' {
            e += 1;
        }
        e
    }

    /// whether `key` is stored (`false` for a key that could reach an object prototype); a
    /// repeat is kept
    fn assign(&self, seen: &mut HashSet<String>, key: &str) -> bool {
        if matches!(key, "__proto__" | "constructor" | "prototype") {
            return false;
        }
        seen.insert(key.to_string());
        true
    }

    fn scalar(&self, raw: &[char]) -> R<Val> {
        let t = trim(raw);
        let s = string(t);
        let s = s.as_str();
        match s {
            "" | "~" | "null" | "Null" | "NULL" => return Ok(Val::Null),
            "true" | "True" | "TRUE" => return Ok(Val::Bool(true)),
            "false" | "False" | "FALSE" => return Ok(Val::Bool(false)),
            _ => {}
        }
        let c = s.chars().next().unwrap();
        if matches!(c, '!' | '&' | '*') {
            return Err("tags (`!`) are not supported".into());
        }
        if c == '@' || c == '`' {
            return Err(format!("`{c}` is reserved and cannot start a plain value"));
        }
        if c != '-' && c != '+' && c != '.' && !c.is_ascii_digit() {
            return Ok(Val::Str(s.to_string()));
        }
        Ok(match plain_number(s) {
            Some(f) => Val::Num(f),
            None => Val::Str(s.to_string()),
        })
    }

    fn plain_start(&self, text: &[char], after_key: bool) -> R<()> {
        let Some(&c) = text.first() else { return Ok(()) };
        if c == '|' || c == '>' {
            return Err("a line break is expected".into());
        }
        if "]{},%".contains(c) {
            return Err("bad indentation of a mapping entry".into());
        }
        if (c == '-' || c == '?') && (is_sob(text.get(1).copied()) || ((c == '-' || after_key) && text.len() == 1)) {
            return Err("bad indentation of a mapping entry".into());
        }
        Ok(())
    }

    fn printable(&self, start: usize, end: usize) -> R<()> {
        match non_printable(&self.src, start, end) {
            Some(_) => Err("the stream contains non-printable characters".into()),
            None => Ok(()),
        }
    }

    fn printable_quoted(&self, start: usize, end: usize) -> R<()> {
        for i in start..end {
            let c = self.src[i] as u32;
            if c < 0x20 && c != 9 && c != 10 && c != 13 {
                return Err("expected valid JSON character".into());
            }
        }
        Ok(())
    }

    fn skip(&self, mut pos: usize, limit: usize) -> usize {
        let s = &self.src;
        while pos < limit {
            let c = s[pos];
            if is_sob(Some(c)) {
                pos += 1;
            } else if c == '#' && (pos == self.start || is_js_space(s[pos - 1])) {
                pos = self.line_end(pos).min(limit);
            } else {
                break;
            }
        }
        pos
    }

    fn key_name(&self, v: &Val) -> String {
        key_string(v, &mut HashSet::new())
    }

    fn ref_name_end(&self, pos: usize, limit: usize) -> usize {
        let mut end = pos + 1;
        while end < limit && !is_sob(Some(self.src[end])) && !is_flow_indicator(self.src[end]) {
            end += 1;
        }
        end
    }

    fn read_ref(&self, pos: usize, limit: usize, kind: &str) -> R<(String, usize)> {
        let end = self.ref_name_end(pos, limit);
        if end == pos + 1 {
            return Err(format!("name of an {kind} node must contain at least one character"));
        }
        self.printable(pos + 1, end)?;
        Ok((self.src[pos + 1..end].iter().collect(), end))
    }

    fn take_anchor(&mut self, pos: usize, limit: usize) -> R<(Anchor, usize)> {
        if self.pending.is_some() {
            return Err(DUP_ANCHOR.into());
        }
        let (name, end) = self.read_ref(pos, limit, "anchor")?;
        Ok((Anchor { name, end }, end))
    }

    fn empty_scalar_anchor(&mut self, anchor: Anchor) -> Val {
        let n = self.leaf_plain(Scalar::Null, anchor.end, anchor.end, Style::Plain);
        self.save_anchor(&anchor.name, Val::Null, n);
        Val::Null
    }

    fn resolve_alias(&mut self, pos: usize, limit: usize) -> R<(Val, usize)> {
        if self.pending.is_some() {
            return Err(ALIAS_PROPS.into());
        }
        let (name, end) = self.read_ref(pos, limit, "alias")?;
        let Some((value, target)) = self.anchors.get(&name).cloned() else {
            return Err(format!("unidentified alias `{name}`"));
        };
        let n = self.push(Kind::Alias { name, target }, pos, end);
        self.node = Some(n);
        Ok((value, end))
    }

    /// tree mode: open a collection node at `start` before its entries are read
    fn open_col(&mut self, value: Val, seq: bool, start: usize) -> usize {
        let n = self.push(if seq { Kind::Seq(vec![]) } else { Kind::Map(vec![]) }, start, start);
        self.node = Some(n);
        if let Some(p) = self.pending.take() {
            self.save_anchor(&p.name, value, n);
        }
        n
    }

    fn end_node(&mut self, n: usize, end: usize) {
        self.nodes[n].end = end;
        self.node = Some(n);
    }

    fn flow_entry(&mut self, col: usize, is_map: bool, list: &Rc<RefCell<Vec<Val>>>, seen: &mut HashSet<String>, mut pos: usize, limit: usize, depth: usize, separated: bool) -> R<usize> {
        if !separated {
            return Err("missed comma between flow collection entries".into());
        }
        if self.src.get(pos) == Some(&',') {
            return Err("expected the node content, but found ','".into());
        }
        if !is_map {
            let (v, p) = self.flow(pos, limit, ",]", depth + 1)?;
            list.borrow_mut().push(v);
            let node = self.take(p);
            if let Kind::Seq(items) = &mut self.nodes[col].kind {
                items.push(node);
            }
            return Ok(p);
        }
        let key_at = pos;
        let (key, p) = self.flow(pos, limit, ":,}", depth + 1)?;
        pos = p;
        let key_end = pos;
        let key_range = self.node.map(|n| (self.nodes[n].start, self.nodes[n].end));
        self.node = None;
        let name = self.key_name(&key);
        pos = self.skip(pos, limit);
        if self.src.get(pos) == Some(&':') {
            let (_, p) = self.flow(pos + 1, limit, ",}", depth + 1)?;
            pos = p;
        }
        if self.assign(seen, &name) {
            if let Some((ks, _ke)) = key_range {
                let value = self.take(_ke);
                if let Kind::Map(pairs) = &mut self.nodes[col].kind {
                    pairs.push(Pair { key: name, key_start: ks, key_end: _ke, value });
                }
            }
        }
        let _ = (key_at, key_end);
        Ok(pos)
    }

    fn flow(&mut self, pos: usize, limit: usize, stops: &str, depth: usize) -> R<(Val, usize)> {
        let at = self.skip(pos, limit);
        if at >= limit {
            return self.flow_base(at, limit, stops, depth);
        }
        match self.src[at] {
            '*' => self.resolve_alias(at, limit),
            '&' => {
                let (anchor, end) = self.take_anchor(at, limit)?;
                let cur = self.skip(end, limit);
                let ch = if cur < limit { Some(self.src[cur]) } else { None };
                if ch == Some('&') {
                    return Err(DUP_ANCHOR.into());
                }
                if ch == Some('*') {
                    return Err(ALIAS_PROPS.into());
                }
                if ch.is_none_or(|c| stops.contains(c)) {
                    return Ok((self.empty_scalar_anchor(anchor), cur));
                }
                self.pending = Some(anchor);
                self.flow_base(cur, limit, stops, depth)
            }
            _ => self.flow_base(at, limit, stops, depth),
        }
    }

    fn flow_base(&mut self, pos: usize, limit: usize, stops: &str, depth: usize) -> R<(Val, usize)> {
        let mut pos = self.skip(pos, limit);
        let ch = self.src.get(pos).copied();
        let open = pos;
        if pos < limit && (ch == Some('{') || ch == Some('[')) {
            if depth + 1 > MAX_DEPTH {
                return Err(format!("nesting is deeper than {MAX_DEPTH} levels"));
            }
            let is_map = ch == Some('{');
            let close = if is_map { '}' } else { ']' };
            let list: Rc<RefCell<Vec<Val>>> = Rc::new(RefCell::new(vec![]));
            let value = if is_map { Val::Map } else { Val::Arr(list.clone()) };
            let col = self.open_col(value.clone(), !is_map, open);
            let mut seen = HashSet::new();
            pos += 1;
            let mut separated = true;
            loop {
                pos = self.skip(pos, limit);
                if pos >= limit {
                    return Err(format!("this `{}` is never closed with `{close}`", ch.unwrap()));
                }
                if self.src[pos] == close {
                    self.end_node(col, pos + 1);
                    return Ok((value, pos + 1));
                }
                pos = self.flow_entry(col, is_map, &list, &mut seen, pos, limit, depth, separated)?;
                pos = self.skip(pos, limit);
                separated = self.src.get(pos) == Some(&',');
                if separated {
                    pos += 1;
                }
            }
        }
        if ch == Some('"') || ch == Some('\'') {
            let Some(next) = quoted_end(&self.src, pos, limit) else {
                return Err(format!("this {} quoted value is never closed", if ch == Some('"') { "double" } else { "single" }));
            };
            let raw: Vec<char> = self.src[pos + 1..next - 1].to_vec();
            self.printable_quoted(pos + 1, next - 1)?;
            let value = if ch == Some('"') { unescape_double(&raw)? } else { string(&fold(&raw)).replace("''", "'") };
            let v = Val::Str(value);
            self.leaf(&v, open, next, if ch == Some('"') { Style::Double } else { Style::Single });
            return Ok((v, next));
        }
        let mut end = pos;
        let in_flow = !stops.is_empty();
        if in_flow && matches!(ch, Some('>' | '|' | '%')) {
            return Err(format!("`{}` cannot start a plain value inside `{{…}}` or `[…]`", ch.unwrap()));
        }
        if in_flow && (ch == Some('-') || ch == Some('?')) {
            let next = self.src.get(pos + 1).copied();
            if pos + 1 >= limit || next.is_some_and(is_flow_indicator) || (ch == Some('-') && is_sob(next)) {
                return Err("missed comma between flow collection entries".into());
            }
        }
        while end < limit {
            let c = self.src[end];
            let hit = stops.contains(c) || (in_flow && ((c == ':' && stops.contains('}')) || is_flow_indicator(c)));
            if hit && (c != ':' || end + 1 >= limit || self.src.get(end + 1).is_none_or(|n| is_js_space(*n) || is_flow_indicator(*n))) {
                break;
            }
            if c == '#' && end > pos && is_js_space(self.src[end - 1]) {
                self.printable(pos, end)?;
                let value = self.scalar(&fold(trim(&self.src[pos..end])))?;
                self.plain_leaf(&value, pos, end);
                return Ok((value, self.line_end(end).min(limit)));
            }
            end += 1;
        }
        self.printable(pos, end)?;
        let value = self.scalar(&fold(trim(&self.src[pos..end])))?;
        self.plain_leaf(&value, pos, end);
        Ok((value, end))
    }

    /// a plain flow scalar in `[start, end)`, without the blanks around it
    fn plain_leaf(&mut self, value: &Val, start: usize, mut end: usize) {
        while end > start && is_sob(Some(self.src[end - 1])) {
            end -= 1;
        }
        self.leaf(value, start, end, Style::Plain);
    }


    fn block_scalar(&mut self, header: &[char], parent_indent: isize) -> R<String> {
        let folded = header.first() == Some(&'>');
        let mut chomp = ' ';
        if header.contains(&'-') {
            chomp = '-';
        } else if header.contains(&'+') {
            chomp = '+';
        }
        let mut indent: isize = match header.iter().find(|c| ('1'..='9').contains(c)) {
            Some(d) => parent_indent + d.to_digit(10).unwrap() as isize,
            None => -1,
        };
        let mut out: Vec<Vec<char>> = vec![];
        while self.i < self.lines.len() {
            let line = self.lines[self.i].clone();
            if trim(&line).is_empty() {
                out.push(vec![]);
                self.i += 1;
                continue;
            }
            let k = leading(&line) as isize;
            if indent == -1 {
                if k <= parent_indent {
                    break;
                }
                indent = k;
            }
            if k < indent {
                break;
            }
            let at = self.at[self.i];
            self.printable(at, at + line.len())?;
            out.push(line[(indent as usize).min(line.len())..].to_vec());
            self.i += 1;
        }
        let mut trailing = 0;
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
            trailing += 1;
        }
        let text: String;
        if folded {
            let mut t = String::new();
            for i in 0..out.len() {
                let cur = &out[i];
                if i > 0 {
                    let prev = &out[i - 1];
                    if cur.is_empty() {
                        t.push('\n');
                    } else if !prev.is_empty() {
                        let lb = |l: &Vec<char>| matches!(l.first(), Some(' ' | '\t'));
                        t.push(if lb(prev) || lb(cur) { '\n' } else { ' ' });
                    }
                }
                t.push_str(&string(cur));
            }
            text = t;
        } else {
            text = out.iter().map(|l| string(l)).collect::<Vec<_>>().join("\n");
        }
        if out.is_empty() {
            return Ok(if chomp == '+' { "\n".repeat(trailing) } else { String::new() });
        }
        Ok(match chomp {
            '-' => text,
            '+' => text + &"\n".repeat(trailing + 1),
            _ => text + "\n",
        })
    }

    fn anchors_mapping(&self, text: &[char], indent: isize) -> bool {
        // `&a` alone
        if !(text.first() == Some(&'&') && text.len() > 1 && !text.iter().any(|c| is_js_space(*c))) {
            return false;
        }
        let mut j = self.i;
        while j < self.lines.len() && trim(&self.lines[j]).is_empty() {
            j += 1;
        }
        let line = self.line(j);
        leading(line) as isize > indent && split_key(trim(line)).is_some()
    }

    fn inline_alias(&mut self, at: usize) -> R<Val> {
        let (value, end) = self.resolve_alias(at, self.end)?;
        self.end_flow(value, end)
    }

    /// the value starting at offset `at` (`after_key`: it follows `key:`); line `self.i - 1` holds it
    fn inline_value(&mut self, rest: &[char], at: usize, indent: isize, depth: usize, after_key: bool) -> R<Val> {
        if rest.first() == Some(&'&') {
            return self.inline_anchored(at, indent, depth, after_key);
        }
        if rest.first() == Some(&'*') {
            return self.inline_alias(at);
        }
        self.inline_base(rest, at, indent, depth, after_key)
    }

    fn inline_anchored(&mut self, at: usize, indent: isize, depth: usize, after_key: bool) -> R<Val> {
        let line_end_pos = self.at[self.i - 1] + self.lines[self.i - 1].len();
        let (anchor, end) = self.take_anchor(at, line_end_pos)?;
        let after: Vec<char> = self.src[end..line_end_pos].to_vec();
        let next_at = end + leading(&after);
        let next_rest: Vec<char> = trim(&after).to_vec();
        if next_rest.first() == Some(&'&') {
            return Err(DUP_ANCHOR.into());
        }
        if trim(strip_comment(&next_rest)).is_empty() {
            return self.anchor_block_or_empty(anchor, indent, depth, after_key);
        }
        self.pending = Some(anchor);
        if next_rest.first() == Some(&'*') {
            return self.inline_alias(next_at);
        }
        self.inline_base(&next_rest, next_at, indent, depth, after_key)
    }

    fn anchor_block_or_empty(&mut self, anchor: Anchor, indent: isize, depth: usize, after_key: bool) -> R<Val> {
        self.skip_blank();
        let next: isize = if self.i < self.lines.len() { self.indent(false)? as isize } else { -1 };
        let seq = after_key && next >= 0 && {
            let l = &self.lines[self.i];
            is_seq_item(&l[(next as usize).min(l.len())..])
        };
        if next > indent || (seq && next == indent) {
            self.pending = Some(anchor);
            return self.block(if seq { indent } else { indent + 1 }, depth);
        }
        Ok(self.empty_scalar_anchor(anchor))
    }

    fn inline_base(&mut self, rest: &[char], at: usize, indent: isize, depth: usize, after_key: bool) -> R<Val> {
        let first = rest.first().copied();
        if (first == Some('|') || first == Some('>')) && is_block_header(rest) {
            let header = self.i - 1;
            let value = self.block_scalar(rest, indent)?;
            let mut last = self.i - 1;
            while last > header && trim(&self.lines[last]).is_empty() {
                last -= 1;
            }
            let end = if last > header { self.at[last] + trim_end(&self.lines[last]).len() } else { at + trim_end(strip_comment(rest)).len() };
            let v = Val::Str(value);
            self.leaf(&v, at, end, if first == Some('|') { Style::Literal } else { Style::Folded });
            return Ok(v);
        }
        if matches!(first, Some('{' | '[' | '"' | '\'')) {
            let (value, end) = self.flow(at, self.end, "", depth)?;
            return self.end_flow(value, end);
        }
        let body = strip_comment(rest);
        let mut text: Vec<char> = trim(body).to_vec();
        let mut text_end = at + text.len();
        self.printable(at, text_end)?;
        if self.anchors_mapping(&text, indent) {
            return Err(NO_ANCHORS.into());
        }
        self.plain_start(&text, after_key)?;
        if mapping_indicator(&text, true).is_some() {
            return Err("bad indentation of a mapping entry".into());
        }
        let mut commented = body.len() < rest.len();
        let mut broken = false;
        let tabs = indent < 0 && !self.line(self.i - 1).starts_with(&[' ']);
        while self.i < self.lines.len() {
            let line = self.lines[self.i].clone();
            if trim(&line).is_empty() {
                let mut j = self.i;
                while j < self.lines.len() && trim(&self.lines[j]).is_empty() {
                    j += 1;
                }
                if j >= self.lines.len() || leading(&self.lines[j]) as isize <= indent {
                    break;
                }
                text.extend(std::iter::repeat_n('\n', j - self.i));
                broken = true;
                self.i = j;
                continue;
            }
            if leading(&line) as isize <= indent {
                break;
            }
            let from = self.at[self.i] + leading(&line);
            if line[leading(&line)..].first() == Some(&'#') {
                commented = true;
                self.i += 1;
                continue;
            }
            if !tabs && line.first() == Some(&'\t') {
                return Err("tab characters must not be used in indentation".into());
            }
            if commented {
                return Err("bad indentation of a mapping entry".into());
            }
            let line_body = strip_comment(&line);
            let more = trim(line_body);
            if line_body.len() < line.len() {
                commented = true;
            }
            if mapping_indicator(more, false).is_some() {
                return Err("bad indentation of a mapping entry".into());
            }
            self.printable(from, from + more.len())?;
            if !broken {
                text.push(' ');
            }
            text.extend(more);
            broken = false;
            text_end = from + more.len();
            self.i += 1;
        }
        let mut cut = text.len();
        while cut > 0 && text[cut - 1] == '\n' {
            cut -= 1;
        }
        text.truncate(cut);
        let value = self.scalar(&text)?;
        self.leaf(&value, at, text_end, Style::Plain);
        Ok(value)
    }

    fn end_flow(&mut self, value: Val, end: usize) -> R<Val> {
        let line = self.line_of(end, self.i - 1);
        let tail_end = self.line_end(end).min(self.end);
        let tail = strip_comment(&self.src[end..tail_end]);
        if !trim(tail).is_empty() {
            return Err("unexpected content after a value".into());
        }
        self.i = line + 1;
        Ok(value)
    }

    fn block(&mut self, min_indent: isize, depth: usize) -> R<Val> {
        // an anchor on a block of its own line, or an anchor with nothing to hold it
        self.skip_blank();
        if !(self.i < self.lines.len() && self.indent(depth == 0)? as isize >= min_indent) {
            if let Some(p) = self.pending.take() {
                return Ok(self.empty_scalar_anchor(p));
            }
            return self.block_base(min_indent, depth);
        }
        let indent = self.indent(depth == 0)?;
        let line = &self.lines[self.i];
        let line = &line[indent.min(line.len())..];
        if split_key(line).is_none() && !is_seq_item(line) && line.first() == Some(&'&') {
            let line_at = self.at[self.i] + indent;
            let line_end_pos = self.at[self.i] + self.lines[self.i].len();
            let (anchor, end) = self.take_anchor(line_at, line_end_pos)?;
            if trim(strip_comment(&self.src[end..line_end_pos])).is_empty() {
                self.i += 1;
                self.pending = Some(anchor);
                return self.block(indent as isize, depth);
            }
            return self.block_base(min_indent, depth);
        }
        self.block_base(min_indent, depth)
    }

    fn block_base(&mut self, min_indent: isize, depth: usize) -> R<Val> {
        self.node = None;
        self.skip_blank();
        if self.i >= self.lines.len() {
            return Ok(Val::Null);
        }
        let indent = self.indent(depth == 0)?;
        if (indent as isize) < min_indent {
            return Ok(Val::Null);
        }
        let line_at = self.at[self.i] + indent;
        if depth + 1 > MAX_DEPTH {
            return Err(format!("nesting is deeper than {MAX_DEPTH} levels"));
        }
        let raw = self.lines[self.i].clone();
        let line = raw[indent.min(raw.len())..].to_vec();

        if is_seq_item(&line) {
            let out: Rc<RefCell<Vec<Val>>> = Rc::new(RefCell::new(vec![]));
            let mut seq_end = line_at + 1;
            let seq = self.open_col(Val::Arr(out.clone()), true, line_at);
            while self.i < self.lines.len() {
                self.skip_blank();
                if self.i >= self.lines.len() {
                    break;
                }
                if self.indent(false)? != indent {
                    break;
                }
                let cur = self.lines[self.i][indent.min(self.lines[self.i].len())..].to_vec();
                if !is_seq_item(&cur) {
                    break;
                }
                let rest = &cur[1..];
                let pad = leading(rest) + 1;
                let rest_at = self.at[self.i] + indent + pad;
                let body = trim(strip_comment(rest)).to_vec();
                let v;
                if body.is_empty() {
                    self.i += 1;
                    v = self.block(indent as isize + 1, depth + 1)?;
                } else if split_key(&body).is_some() || is_seq_item(&body) {
                    let mut nl = vec![' '; indent + pad];
                    nl.extend(&rest[leading(rest)..]);
                    self.lines[self.i] = nl;
                    v = self.block((indent + pad) as isize, depth + 1)?;
                } else {
                    self.i += 1;
                    v = self.inline_value(trim(rest), rest_at, indent as isize, depth + 1, false)?;
                }
                out.borrow_mut().push(v);
                let node = self.take(rest_at - pad + 1);
                if let Kind::Seq(items) = &mut self.nodes[seq].kind {
                    items.push(node);
                }
                seq_end = seq_end.max(rest_at - pad + 1).max(self.nodes[node].end);
            }
            self.end_node(seq, seq_end);
            return Ok(Val::Arr(out));
        }

        if split_key(&line).is_none() {
            self.i += 1;
            let tab = raw[..indent.min(raw.len())].iter().position(|c| *c == '\t').map_or(-1, |p| p as isize);
            let min = min_indent.max(tab);
            return self.inline_value(trim(&line), line_at, min - 1, depth, false);
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut map_end = line_at;
        let map = self.open_col(Val::Map, false, line_at);
        while self.i < self.lines.len() {
            self.skip_blank();
            if self.i >= self.lines.len() {
                break;
            }
            let k = self.indent(false)?;
            if k < indent {
                break;
            }
            if k > indent {
                return Err("bad indentation of a mapping entry".into());
            }
            let cur = self.lines[self.i][indent.min(self.lines[self.i].len())..].to_vec();
            let Some((key_len, length)) = split_key(&cur) else {
                return Err("can not read a block mapping entry".into());
            };
            let key_at = self.at[self.i] + indent;
            let key_end = key_at + key_len;
            let (kv, _) = self.flow(key_at, key_end, "", depth)?;
            let key = self.key_name(&kv);
            let rest = cur[length.min(cur.len())..].to_vec();
            let rest_at = key_at + length;
            self.i += 1;
            self.node = None;
            if trim(strip_comment(&rest)).is_empty() {
                self.skip_blank();
                if self.i < self.lines.len() {
                    let next = self.indent(false)?;
                    let nl = &self.lines[self.i];
                    let seq = is_seq_item(&nl[next.min(nl.len())..]);
                    if next > indent || (seq && next == indent) {
                        self.block(if seq { indent as isize } else { indent as isize + 1 }, depth + 1)?;
                    }
                }
            } else {
                self.inline_value(trim(&rest), rest_at, indent as isize, depth + 1, true)?;
            }
            let node = self.take(rest_at);
            if self.assign(&mut seen, &key) {
                if let Kind::Map(pairs) = &mut self.nodes[map].kind {
                    pairs.push(Pair { key, key_start: key_at, key_end, value: node });
                }
            }
            map_end = map_end.max(key_end + 1).max(self.nodes[node].end);
        }
        self.end_node(map, map_end);
        Ok(Val::Map)
    }

    /// the root: a flow collection, or the first block (anything after it is an error, but
    /// for a `...` line)
    fn read(&mut self) -> R<Option<usize>> {
        let mut from = self.skip(self.start, self.end);
        let l = self.line_of(from, 0);
        if from == self.at[l] && trim_end(self.line(l)) == ['-', '-', '-'] {
            from = self.skip(from + 3, self.end);
        }
        // an anchor before a flow collection: `&a { … }`
        let flow_at = if self.src.get(from) == Some(&'&') { self.skip(self.ref_name_end(from, self.end), self.end) } else { from };
        let ch = self.src.get(flow_at).copied();
        if flow_at < self.end && (ch == Some('{') || ch == Some('[')) {
            let (_, end) = self.flow(from, self.end, "", 0)?;
            let rest = self.skip(end, self.end);
            if rest >= self.end {
                return Ok(self.node);
            }
            // anything after it is read again as a block, as Mermaid does
            self.pending = None;
            self.anchors.clear();
        }
        // the root block, and after it only a `...` line
        self.skip_blank();
        if self.i >= self.lines.len() || trim(&self.lines[self.i]) == ['.', '.', '.'] {
            return Ok(None);
        }
        let from_line = self.i;
        self.block(0, 0)?;
        if self.i == from_line {
            self.i += 1;
        }
        let root = self.node;
        self.skip_blank();
        if self.i < self.lines.len() && trim(&self.lines[self.i]) != ['.', '.', '.'] {
            return Err(END_EXPECTED.into());
        }
        Ok(root)
    }
}

/// Read `text` as the YAML diagram's body: `indent` is stripped from each line that starts with
/// it. The first error is returned.
pub fn parse(text: &str, indent: &str) -> R<Tree> {
    let mut r = Reader::new(text, indent);
    if r.src.contains(&'\0') {
        return Err("null byte is not allowed in input".into());
    }
    let root = r.read()?;
    Ok(Tree { nodes: r.nodes, root, src: r.src })
}
