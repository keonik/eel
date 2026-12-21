//! The gantt lexer: the start conditions and rules of Mermaid's own (`diagram-gantt`'s
//! `lexer.ts`, checked token by token against the jison lexer of Mermaid 12). The first rule that
//! matches wins (not the longest), keywords are case-insensitive (ASCII letters only) and keywords
//! ending in a word character end in `\b`. It reads the prepared text (`prep.rs`: comments and
//! directives removed, CR as LF, entities as placeholders, a line break appended) and writes
//! `(kind, start, end)` tokens; no token owns a string. Every scan is linear in the text it
//! consumes. Comments (`%…`) are skipped without a token.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum K {
    Gantt,
    DateFormat,
    InclusiveEndDates,
    TopAxis,
    AxisFormat,
    TickInterval,
    Includes,
    Excludes,
    TodayMarker,
    Weekday(u8),
    Weekend(u8),
    Date,
    Title,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultiline,
    AccDescrMultilineValue,
    AccDescrMultilineEnd,
    AccDescription,
    Section,
    TaskText,
    TaskData,
    Colon,
    ClickKeyword,
    ClickId,
    ClickEnd,
    HrefKeyword,
    Href,
    HrefEnd,
    CallKeyword,
    CallbackName,
    CallbackEmptyArgs,
    CallbackArgsOpen,
    CallbackArgs,
    CallbackArgsClose,
    /// `%%{` with no directive name: jison throws on the next token
    OpenDirective,
    Newline,
    /// jison's `EOF`: the text ended outside every value
    Eof,
    /// the text ended inside a value (an unclosed `accDescr {`, link, call or click)
    EndInValue,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub k: K,
    pub s: u32,
    pub e: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMulti,
    Click,
    Href,
    CallbackName,
    CallbackArgs,
}

/// a JS regex word character
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// JS `\s` for a byte of the text's first character (see `char_space`)
fn char_space(t: &str, p: usize) -> Option<usize> {
    // the length of the `\s` character at `p`, if it is one
    let c = t[p..].chars().next()?;
    crate::shared::yaml::is_js_space(c).then_some(c.len_utf8())
}

/// the end of the run of `\s` from `p`
fn spaces(t: &str, mut p: usize) -> usize {
    let b = t.as_bytes();
    while p < b.len() {
        if b[p] < 0x80 {
            if matches!(b[p], b' ' | 9..=13) {
                p += 1;
            } else {
                break;
            }
        } else if let Some(n) = char_space(t, p) {
            p += n;
        } else {
            break;
        }
    }
    p
}

const VALUE_KEYWORDS: [(&str, K, bool); 8] = [
    ("dateformat", K::DateFormat, false),
    ("inclusiveenddates", K::InclusiveEndDates, false),
    ("topaxis", K::TopAxis, false),
    ("axisformat", K::AxisFormat, false),
    ("tickinterval", K::TickInterval, false),
    ("includes", K::Includes, false),
    ("excludes", K::Excludes, false),
    ("todaymarker", K::TodayMarker, true),
];
const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const WEEKENDS: [&str; 2] = ["friday", "saturday"];

struct Lexer<'a> {
    t: &'a str,
    b: &'a [u8],
    /// length of the text without the appended line break
    len: usize,
    /// length with it
    n: usize,
    p: usize,
    state: S,
    stack: Vec<S>,
    out: Vec<Tok>,
}

pub(crate) fn lex(text: &str) -> Vec<Tok> {
    let b = text.as_bytes();
    let n = b.len();
    let mut lx = Lexer { t: text, b, len: n.saturating_sub(1), n, p: 0, state: S::Initial, stack: Vec::new(), out: Vec::with_capacity(n / 8 + 8) };
    lx.run();
    lx.out
}

impl Lexer<'_> {
    fn emit(&mut self, k: K, s: usize, e: usize) {
        self.out.push(Tok { k, s: s as u32, e: e as u32 });
        self.p = e;
    }

    fn emit_to(&mut self, k: K, s: usize, e: usize, next: usize) {
        self.out.push(Tok { k, s: s as u32, e: e as u32 });
        self.p = next;
    }

    fn run(&mut self) {
        // `trimStart`: v12 trimmed leading blanks (the prepared text is already trimmed)
        self.p = spaces(self.t, 0).min(self.len);
        while self.p < self.n {
            match self.state {
                S::Initial => self.initial(),
                S::AccTitle | S::AccDescr => self.acc_value(),
                S::AccDescrMulti => self.acc_descr_multi(),
                S::Click => self.click(),
                S::Href => self.href(),
                S::CallbackName => self.callback_name(),
                S::CallbackArgs => self.callback_args(),
            }
        }
        let k = if self.state == S::Initial { K::Eof } else { K::EndInValue };
        self.emit(k, self.len, self.len);
    }

    /// the first LF at or after `q` (`[^\n]*` ends there), else the end
    fn line_end(&self, q: usize) -> usize {
        if q >= self.n {
            return self.n;
        }
        self.b[q..].iter().position(|&c| c == b'\n').map_or(self.n, |p| q + p)
    }

    fn until(&self, c: u8, q: usize) -> usize {
        if q >= self.n {
            return self.n;
        }
        self.b[q..].iter().position(|&x| x == c).map_or(self.n, |p| q + p)
    }

    /// the end of the run of `[^#\n;]` (`[^\n;]` with `hash`) from `q`
    fn values(&self, q: usize, hash: bool) -> usize {
        let mut j = q;
        while j < self.n {
            let c = self.b[j];
            if c == b'\n' || c == b';' || (c == b'#' && !hash) {
                break;
            }
            j += 1;
        }
        j
    }

    /// the end of one `\s` at `q`, or none
    fn space(&self, q: usize) -> Option<usize> {
        if q >= self.n {
            return None;
        }
        char_space(self.t, q).map(|l| q + l)
    }

    /// whether the case-insensitive literal `word` (lower case) is at `q`
    fn literal(&self, word: &str, q: usize) -> bool {
        let w = word.as_bytes();
        q + w.len() <= self.n && self.b[q..q + w.len()].iter().zip(w).all(|(a, b)| a.to_ascii_lowercase() == *b)
    }

    /// `literal` followed by jison's `\b`
    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !self.b.get(q + word.len()).is_some_and(|&c| is_word(c))
    }

    fn spaces(&self, q: usize) -> usize {
        spaces(self.t, q)
    }

    fn initial(&mut self) {
        let p = self.p;
        if self.skipped() || self.keywords() {
            return;
        }
        let b = self.b;
        if b[p] == b':' {
            // `:[^#\n;]+` and `:`
            let e = self.values(p + 1, false);
            if e > p + 1 {
                self.emit(K::TaskData, p, e);
            } else {
                self.emit(K::Colon, p, p + 1);
            }
            return;
        }
        // `[^:\n]+`
        let mut e = p + 1;
        while e < self.n && b[e] != b':' && b[e] != b'\n' {
            e += 1;
        }
        self.emit(K::TaskText, p, e);
    }

    /// the rules up to `\s+`; true when one matched
    fn skipped(&mut self) -> bool {
        let (b, p) = (self.b, self.p);
        let c = b[p];
        if c == b'%' && b.get(p + 1) == Some(&b'%') && b.get(p + 2) == Some(&b'{') {
            let e = self.line_end(p + 3);
            self.emit(K::OpenDirective, p, p + 3);
            // the lexical error to the line end
            self.p = e;
            return true;
        }
        if (c | 0x20) == b'a' && self.acc() {
            return true;
        }
        if c == b'%' {
            let mut e = self.line_end(p);
            if b.get(p + 1) != Some(&b'%') {
                while b.get(e) == Some(&b'\n') && e < self.n {
                    e += 1;
                }
            }
            self.p = e;
            return true;
        }
        // `[^\}]%` after one UTF-16 unit: an astral character is two, so no `%` follows its first
        let w = self.t[p..].chars().next().map_or(1, char::len_utf8);
        let q = p + w;
        if c != b'}' && w < 4 && b.get(q) == Some(&b'%') && q < self.n {
            self.p = self.line_end(q);
            return true;
        }
        if c == b'\n' {
            let mut e = p + 1;
            while e < self.n && b[e] == b'\n' {
                e += 1;
            }
            self.emit(K::Newline, p, e);
            return true;
        }
        if c == b' ' || (9..=13).contains(&c) || (c >= 0x80 && char_space(self.t, p).is_some()) {
            self.p = self.spaces(p);
            return true;
        }
        false
    }

    /// the keyword rules, `href[\s]+["]` to `section\s[^\n]+`
    fn keywords(&mut self) -> bool {
        let p = self.p;
        let c = self.b[p];
        let l = c.to_ascii_lowercase();
        match l {
            b'h' => return self.href_keyword(),
            b'c' => return self.opener("call", K::CallKeyword, S::CallbackName) || self.opener("click", K::ClickKeyword, S::Click),
            b'g' if self.keyword("gantt", p) => {
                self.emit(K::Gantt, p, p + 5);
                return true;
            }
            _ => {}
        }
        if self.value_keyword(l) {
            return true;
        }
        if l == b'w' {
            return self.week();
        }
        if c.is_ascii_digit() {
            return self.date();
        }
        match l {
            b't' => self.line("title", K::Title),
            b'a' => self.acc_description(),
            b's' => self.line("section", K::Section),
            _ => false,
        }
    }

    fn href_keyword(&mut self) -> bool {
        let p = self.p;
        if !self.literal("href", p) {
            return false;
        }
        let j = self.spaces(p + 4);
        if j == p + 4 || self.b.get(j) != Some(&b'"') || j >= self.n {
            return false;
        }
        self.emit(K::HrefKeyword, p, j + 1);
        self.stack.push(self.state);
        self.state = S::Href;
        true
    }

    /// `call[\s]+` and `click[\s]+`: the keyword and its blanks, one token
    fn opener(&mut self, word: &str, k: K, state: S) -> bool {
        let p = self.p;
        if !self.literal(word, p) {
            return false;
        }
        let j = self.spaces(p + word.len());
        if j == p + word.len() {
            return false;
        }
        self.emit(k, p, j);
        self.stack.push(self.state);
        self.state = state;
        true
    }

    fn value_keyword(&mut self, l: u8) -> bool {
        let p = self.p;
        for (word, k, hash) in VALUE_KEYWORDS {
            if word.as_bytes()[0] != l {
                continue;
            }
            if matches!(k, K::InclusiveEndDates | K::TopAxis) {
                if !self.keyword(word, p) {
                    continue;
                }
                self.emit(k, p, p + word.len());
                return true;
            }
            if !self.literal(word, p) {
                continue;
            }
            let Some(after) = self.space(p + word.len()) else { continue };
            let e = self.values(after, hash);
            if e == after {
                continue;
            }
            self.emit(k, p, e);
            return true;
        }
        false
    }

    /// `weekday\s+<day>\b` and `weekend\s+(friday|saturday)\b`
    fn week(&mut self) -> bool {
        let p = self.p;
        let weekday = self.literal("weekday", p);
        if !weekday && !self.literal("weekend", p) {
            return false;
        }
        let j = self.spaces(p + 7);
        if j == p + 7 {
            return false;
        }
        let days: &[&str] = if weekday { &WEEKDAYS } else { &WEEKENDS };
        for (i, day) in days.iter().enumerate() {
            if self.keyword(day, j) {
                let k = if weekday { K::Weekday(i as u8) } else { K::Weekend(i as u8 + 4) };
                self.emit(k, p, j + day.len());
                return true;
            }
        }
        false
    }

    /// `\d\d\d\d-\d\d-\d\d\b`
    fn date(&mut self) -> bool {
        let (b, p) = (self.b, self.p);
        for k in 0..10 {
            let Some(&c) = b.get(p + k) else { return false };
            if k == 4 || k == 7 {
                if c != b'-' {
                    return false;
                }
            } else if !c.is_ascii_digit() {
                return false;
            }
        }
        if b.get(p + 10).is_some_and(|&c| is_word(c)) {
            return false;
        }
        self.emit(K::Date, p, p + 10);
        true
    }

    /// `title\s[^\n]+` and `section\s[^\n]+`
    fn line(&mut self, word: &str, k: K) -> bool {
        let p = self.p;
        if !self.literal(word, p) {
            return false;
        }
        let Some(after) = self.space(p + word.len()) else { return false };
        let e = self.line_end(after);
        if e == after {
            return false;
        }
        self.emit(k, p, e);
        true
    }

    /// `accDescription\s[^#\n;]+`
    fn acc_description(&mut self) -> bool {
        let p = self.p;
        if !self.literal("accdescription", p) {
            return false;
        }
        let Some(after) = self.space(p + 14) else { return false };
        let e = self.values(after, false);
        if e == after {
            return false;
        }
        self.emit(K::AccDescription, p, e);
        true
    }

    /// `accTitle\s*:\s*`, `accDescr\s*:\s*` and `accDescr\s*\{\s*`
    fn acc(&mut self) -> bool {
        let (b, p) = (self.b, self.p);
        let title = self.literal("acctitle", p);
        if !title && !self.literal("accdescr", p) {
            return false;
        }
        let j = self.spaces(p + 8);
        let d = b.get(j).copied().filter(|_| j < self.n);
        if d == Some(b':') {
            let e = self.spaces(j + 1);
            self.emit(if title { K::AccTitle } else { K::AccDescr }, p, e);
            self.stack.push(S::Initial);
            self.state = if title { S::AccTitle } else { S::AccDescr };
            return true;
        }
        if title || d != Some(b'{') {
            return false;
        }
        let e = self.spaces(j + 1);
        self.emit_to(K::AccDescrMultiline, p, j + 1, e);
        self.stack.push(S::Initial);
        self.state = S::AccDescrMulti;
        true
    }

    /// `[^\n]*` after `accTitle:` or `accDescr:`
    fn acc_value(&mut self) {
        let k = if self.state == S::AccTitle { K::AccTitleValue } else { K::AccDescrValue };
        self.state = self.stack.pop().unwrap_or(S::Initial);
        let e = self.line_end(self.p);
        self.emit(k, self.p, e);
    }

    /// `[\}]` and `[^\}]*`
    fn acc_descr_multi(&mut self) {
        let p = self.p;
        if self.b[p] == b'}' {
            self.state = self.stack.pop().unwrap_or(S::Initial);
            self.emit(K::AccDescrMultilineEnd, p, p + 1);
            return;
        }
        let e = self.until(b'}', p);
        self.emit(K::AccDescrMultilineValue, p, e);
    }

    /// `[\s\n]` (one character) and `[^\s\n]*`
    fn click(&mut self) {
        let p = self.p;
        if let Some(l) = char_space(self.t, p) {
            self.state = self.stack.pop().unwrap_or(S::Initial);
            self.emit(K::ClickEnd, p, p + l);
            return;
        }
        let mut e = p;
        while e < self.n && char_space(self.t, e).is_none() {
            e += self.t[e..].chars().next().map_or(1, char::len_utf8);
        }
        self.emit(K::ClickId, p, e);
    }

    /// `["]` and `[^"]*`
    fn href(&mut self) {
        let p = self.p;
        if self.b[p] == b'"' {
            self.state = self.stack.pop().unwrap_or(S::Initial);
            self.emit(K::HrefEnd, p, p + 1);
            return;
        }
        let e = self.until(b'"', p);
        self.emit(K::Href, p, e);
    }

    /// `\([\s]*\)`, `\(` and `[^(]*`
    fn callback_name(&mut self) {
        let p = self.p;
        if self.b[p] == b'(' {
            let j = self.spaces(p + 1);
            self.state = self.stack.pop().unwrap_or(S::Initial);
            if j < self.n && self.b[j] == b')' {
                self.emit(K::CallbackEmptyArgs, p, j + 1);
                return;
            }
            self.stack.push(self.state);
            self.state = S::CallbackArgs;
            self.emit(K::CallbackArgsOpen, p, p + 1);
            return;
        }
        let e = self.until(b'(', p);
        self.emit(K::CallbackName, p, e);
    }

    /// `\)` and `[^)]*`
    fn callback_args(&mut self) {
        let p = self.p;
        if self.b[p] == b')' {
            self.state = self.stack.pop().unwrap_or(S::Initial);
            self.emit(K::CallbackArgsClose, p, p + 1);
            return;
        }
        let e = self.until(b')', p);
        self.emit(K::CallbackArgs, p, e);
    }
}
