//! The venn lexer: the start conditions and rule order of Mermaid 12's `venn.jison` (as Mermaid
//! 13's `diagram-venn` lexer keeps them), over the prepared text. The first rule that matches
//! wins; keywords ignore case (ASCII only) and end at a word boundary. A character no rule takes
//! is an `Error` token, which makes the parser reject the text.

use crate::shared::yaml::is_js_space;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum K {
    Venn,
    Title,
    Set,
    Union,
    Text,
    Style,
    IndentText,
    IndentTextKeyword,
    QuotedLabel,
    Label,
    Numeric,
    HexColor,
    RgbaColor,
    RgbColor,
    Identifier,
    String,
    Comma,
    Colon,
    Newline,
    Eof,
    Error,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub k: K,
    pub s: u32,
    pub e: u32,
}

#[derive(PartialEq, Clone, Copy)]
enum State {
    Initial,
    Bol,
}

struct Lexer<'a> {
    s: &'a str,
    t: &'a [u8],
    n: usize,
    p: usize,
    state: State,
    indent: bool,
    toks: Vec<Tok>,
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

fn is_rgb_digit(b: u8) -> bool {
    b.is_ascii_digit() || b == b'.'
}

/// lex the prepared text (which ends in a line break); the list ends with `K::Eof`
pub(crate) fn lex(text: &str) -> Vec<Tok> {
    let mut lx = Lexer { s: text, t: text.as_bytes(), n: text.len(), p: 0, state: State::Initial, indent: false, toks: Vec::with_capacity(text.len() / 4 + 8) };
    while lx.p < lx.n {
        lx.step();
    }
    lx.toks.push(Tok { k: K::Eof, s: lx.n as u32, e: lx.n as u32 });
    lx.toks
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> u8 {
        self.t.get(i).copied().unwrap_or(0)
    }

    fn emit(&mut self, k: K, s: usize, e: usize) {
        self.toks.push(Tok { k, s: s as u32, e: e as u32 });
        self.p = e;
    }

    fn comment(&mut self, s: usize, e: usize) {
        self.p = e;
        let _ = s;
    }

    /// the end of the line that holds `q` (the next `\n`, or the end)
    fn line_end(&self, q: usize) -> usize {
        if q >= self.n {
            return self.n;
        }
        self.t[q..].iter().position(|&b| b == b'\n').map_or(self.n, |p| q + p)
    }

    fn blanks(&self, mut q: usize) -> usize {
        while matches!(self.at(q), b' ' | b'\t') {
            q += 1;
        }
        q
    }

    /// JS `\s*` from `q`
    fn spaces(&self, mut q: usize) -> usize {
        loop {
            match self.s.get(q..).and_then(|r| r.chars().next()) {
                Some(c) if is_js_space(c) => q += c.len_utf8(),
                _ => return q,
            }
        }
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        self.t.get(q..q + word.len()).is_some_and(|w| w.eq_ignore_ascii_case(word.as_bytes()))
    }

    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !is_word(self.at(q + word.len()))
    }

    fn char_end(&self, q: usize) -> usize {
        q + self.s[q..].chars().next().map_or(1, |c| c.len_utf8())
    }

    fn step(&mut self) {
        let p = self.p;
        let c = self.t[p];
        let d = self.at(p + 1);
        // `%%(?!\{)[^\n]*`, then `[^}]%%[^\n]*` (which takes the character before the `%%`; a
        // character outside the BMP is two UTF-16 units there, so the rule starts too late)
        let cl = if c < 0x80 { 1 } else { self.char_end(p) - p };
        if (c == b'%' && d == b'%' && self.at(p + 2) != b'{') || (c != b'}' && cl < 4 && self.at(p + cl) == b'%' && self.at(p + cl + 1) == b'%') {
            let e = self.line_end(p + cl);
            self.comment(p, e);
            return;
        }
        if self.state == State::Bol && self.bol(c) {
            return;
        }
        if c == b'\n' {
            let mut e = p + 1;
            while self.at(e) == b'\n' {
                e += 1;
            }
            self.emit(K::Newline, p, e);
            self.state = State::Bol;
            return;
        }
        if c == b'%' && d == b'%' {
            let e = self.line_end(p + 2);
            self.comment(p, e);
            return;
        }
        if c == b' ' || c == b'\t' {
            self.p = self.blanks(p);
            return;
        }
        if !self.word(c) && !self.punctuation(c) {
            let e = self.char_end(p);
            self.emit(K::Error, p, e);
        }
    }

    fn bol(&mut self, c: u8) -> bool {
        let p = self.p;
        if c == b' ' || c == b'\t' {
            let b = self.blanks(p);
            if self.indent && self.keyword("text", b) {
                self.emit(K::IndentText, p, b);
                self.emit(K::IndentTextKeyword, b, b + 4);
                self.state = State::Initial;
                return true;
            }
            self.p = b;
            return true;
        }
        if c == b'\n' {
            return false;
        }
        self.indent = false;
        self.state = State::Initial;
        true
    }

    fn word(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.keywords(c) {
            return true;
        }
        if c == b'[' {
            return self.label();
        }
        let num = self.numeric();
        if num > p {
            self.emit(K::Numeric, p, num);
            return true;
        }
        if c == b'#' {
            return self.hex();
        }
        if c.to_ascii_lowercase() == b'r' && self.rgb() {
            return true;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let mut e = p + 1;
            while is_word(self.at(e)) || self.at(e) == b'-' {
                e += 1;
            }
            self.emit(K::Identifier, p, e);
            return true;
        }
        false
    }

    fn keywords(&mut self, c: u8) -> bool {
        let p = self.p;
        let lc = c.to_ascii_lowercase();
        if lc == b't' && self.literal("title", p) && self.p + 6 < self.n {
            if let Some(sp) = self.s[p + 5..].chars().next() {
                let after = p + 5 + sp.len_utf8();
                if is_js_space(sp) && after < self.n && !is_title_stop(self.at(after)) {
                    let mut e = after + 1;
                    // `[^#\n;]+` over whole characters
                    while e < self.n && !is_title_stop(self.t[e]) {
                        e += 1;
                    }
                    // `after` may sit inside a multi-byte character: take it whole
                    let e = e.max(self.char_end(after));
                    self.emit(K::Title, p, e);
                    return true;
                }
            }
        }
        if lc == b'v' && self.keyword("venn-beta", p) {
            self.emit(K::Venn, p, p + 9);
            return true;
        }
        if lc == b'v' && self.keyword("venn", p) && self.at(p + 4) != b'-' && crate::shared::prep::at_diagram_start(self.s, p) {
            self.emit(K::Venn, p, p + 4);
            return true;
        }
        if lc == b's' && self.keyword("set", p) {
            self.indent = true;
            self.emit(K::Set, p, p + 3);
            return true;
        }
        if lc == b'u' && self.keyword("union", p) {
            self.indent = true;
            self.emit(K::Union, p, p + 5);
            return true;
        }
        if lc == b't' && self.keyword("text", p) {
            self.emit(K::Text, p, p + 4);
            return true;
        }
        if lc == b's' && self.keyword("style", p) {
            self.emit(K::Style, p, p + 5);
            return true;
        }
        false
    }

    fn label(&mut self) -> bool {
        let p = self.p;
        if self.at(p + 1) == b'"' {
            let Some(q) = self.t[p + 2..].iter().position(|&b| b == b'"').map(|x| p + 2 + x) else { return false };
            if self.at(q + 1) != b']' {
                return false;
            }
            self.emit(K::QuotedLabel, p, q + 2);
            return true;
        }
        let mut e = p + 1;
        while e < self.n && self.t[e] != b']' && self.t[e] != b'"' {
            e += 1;
        }
        if e == p + 1 || self.at(e) != b']' {
            return false;
        }
        self.emit(K::Label, p, e + 1);
        true
    }

    fn hex(&mut self) -> bool {
        let p = self.p;
        let mut e = p + 1;
        while e < p + 9 && is_hex(self.at(e)) {
            e += 1;
        }
        if e < p + 4 {
            return false;
        }
        self.emit(K::HexColor, p, e);
        true
    }

    fn rgb(&mut self) -> bool {
        let p = self.p;
        let four = self.literal("rgba(", p);
        if !four && !self.literal("rgb(", p) {
            return false;
        }
        let e = if four { self.numbers(p + 5, 4) } else { self.numbers(p + 4, 3) };
        let Some(e) = e else { return false };
        self.emit(if four { K::RgbaColor } else { K::RgbColor }, p, e);
        true
    }

    fn numbers(&self, from: usize, count: usize) -> Option<usize> {
        let mut q = from;
        for k in 0..count {
            q = self.spaces(q);
            if !is_rgb_digit(self.at(q)) {
                return None;
            }
            while is_rgb_digit(self.at(q)) {
                q += 1;
            }
            q = self.spaces(q);
            let sep = self.at(q);
            if sep != if k == count - 1 { b')' } else { b',' } {
                return None;
            }
            q += 1;
        }
        Some(q)
    }

    fn punctuation(&mut self, c: u8) -> bool {
        let p = self.p;
        match c {
            b'"' => {
                let Some(q) = self.t[p + 1..].iter().position(|&b| b == b'"').map(|x| p + 1 + x) else { return false };
                self.emit(K::String, p, q + 1);
                true
            }
            b',' => {
                self.emit(K::Comma, p, p + 1);
                true
            }
            b':' => {
                self.emit(K::Colon, p, p + 1);
                true
            }
            _ => false,
        }
    }

    /// the end of `[+-]?(\d+(\.\d+)?|\.\d+)` at `p`, or `p`
    fn numeric(&self) -> usize {
        let p = self.p;
        let c = self.at(p);
        let start = if c == b'+' || c == b'-' { p + 1 } else { p };
        let digits = |mut q: usize| {
            while self.at(q).is_ascii_digit() {
                q += 1;
            }
            q
        };
        let fraction = |q: usize| if self.at(q) == b'.' && self.at(q + 1).is_ascii_digit() { digits(q + 2) } else { q };
        if self.at(start).is_ascii_digit() {
            return fraction(digits(start));
        }
        let e = fraction(start);
        if e > start { e } else { p }
    }
}

fn is_title_stop(b: u8) -> bool {
    b == b'#' || b == b'\n' || b == b';'
}
