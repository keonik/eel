//! The cynefin lexer: the token rules of Mermaid 12's Chevrotain lexer (built from
//! `cynefin.langium` and `common.langium`) in its order, over the prepared text. The first rule
//! that matches wins (no longest match), so `complexity` is `complex` and then an error. Where no
//! rule matches, the characters up to the next place where one does are one `Error` token.

use super::model::DOMAIN_NAMES;
use crate::shared::yaml::is_js_space;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum K {
    HeaderColon,
    Header,
    Arrow,
    Colon,
    DomainName,
    AccDescr,
    AccTitle,
    Title,
    String,
    Newline,
    Error,
    Eof,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub k: K,
    pub s: u32,
    pub e: u32,
}

struct Lexer<'a> {
    s: &'a str,
    t: &'a [u8],
    n: usize,
    toks: Vec<Tok>,
    // memos that keep failed scans linear
    string_fails: [usize; 2],
    yaml_fails: usize,
    directive_fails: usize,
    brace_from: usize,
    brace_at: Option<Option<usize>>,
}

fn is_space_at(s: &str, i: usize) -> Option<usize> {
    let c = s[i..].chars().next()?;
    if is_js_space(c) { Some(c.len_utf8()) } else { None }
}

impl<'a> Lexer<'a> {
    fn blanks(&self, mut q: usize) -> usize {
        while q < self.n && matches!(self.t[q], b' ' | b'\t') {
            q += 1;
        }
        q
    }

    fn spaces(&self, mut q: usize) -> usize {
        while q < self.n {
            if self.t[q] < 0x80 {
                if matches!(self.t[q], b' ' | 9..=13) {
                    q += 1;
                } else {
                    break;
                }
            } else if let Some(l) = is_space_at(self.s, q) {
                q += l;
            } else {
                break;
            }
        }
        q
    }

    fn newline(&self, q: usize) -> usize {
        match self.t.get(q) {
            Some(b'\n') => 1,
            Some(b'\r') => {
                if self.t.get(q + 1) == Some(&b'\n') { 2 } else { 1 }
            }
            _ => 0,
        }
    }

    fn line_end(&self, q: usize) -> usize {
        self.t[q.min(self.n)..].iter().position(|&b| b == b'\n' || b == b'\r').map_or(self.n, |p| q + p)
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*` from `q`
    fn line_tail(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n {
            let c = self.t[j];
            if c == b'\n' || c == b'\r' || (c == b'%' && self.t.get(j + 1) == Some(&b'%')) {
                break;
            }
            j += 1;
        }
        j
    }

    fn boundary(&self, q: usize) -> bool {
        q >= self.n || self.t[q] == b'%' && self.t.get(q + 1) == Some(&b'%') || {
            let c = self.t[q];
            if c < 0x80 { matches!(c, b' ' | 9..=13) } else { is_space_at(self.s, q).is_some() }
        }
    }

    fn brace(&mut self, q: usize) -> Option<usize> {
        if let Some(at) = self.brace_at {
            if q >= self.brace_from && (at.is_none() || q <= at.unwrap()) {
                return at;
            }
        }
        self.brace_from = q;
        let at = self.s[q.min(self.n)..].find('}').map(|p| q + p);
        self.brace_at = Some(at);
        at
    }

    fn closer(&self, q: usize) -> Option<usize> {
        let nl = self.newline(q);
        if nl > 0 {
            return Some(q + nl);
        }
        if q >= self.n || is_space_here(self.s, q) { Some(q) } else { None }
    }

    fn header(&self, p: usize) -> Option<(K, usize)> {
        let word = ["cynefin-beta", "cynefin"].into_iter().find(|w| self.s[p..].starts_with(w))?;
        let q = p + word.len();
        if self.t.get(q) == Some(&b':') {
            return Some((K::HeaderColon, q + 1));
        }
        self.boundary(q).then_some((K::Header, q))
    }

    fn acc_descr(&mut self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.t.get(colon) == Some(&b':') {
            return Some(self.line_tail(colon + 1));
        }
        let b = self.spaces(r);
        if self.t.get(b) != Some(&b'{') {
            return None;
        }
        self.brace(b + 1).map(|c| c + 1)
    }

    fn accessibility(&mut self, p: usize) -> Option<(K, usize)> {
        let q = if matches!(self.t[p], b' ' | b'\t') { self.blanks(p) } else { p };
        let rest = &self.s[q..];
        if rest.starts_with("accDescr") {
            if let Some(e) = self.acc_descr(q + 8) {
                return Some((K::AccDescr, e));
            }
        }
        if rest.starts_with("accTitle") {
            let r = self.blanks(q + 8);
            if self.t.get(r) == Some(&b':') {
                return Some((K::AccTitle, self.line_tail(r + 1)));
            }
        }
        if rest.starts_with("title") {
            let r = q + 5;
            let e = if matches!(self.t.get(r), Some(b' ' | b'\t')) { self.line_tail(r + 1) } else { r };
            return Some((K::Title, e));
        }
        None
    }

    fn string(&mut self, p: usize, quote: u8) -> Option<usize> {
        let which = usize::from(quote == b'\'');
        if p < self.string_fails[which] {
            return None;
        }
        let mut j = p + 1;
        while j < self.n {
            let c = self.t[j];
            if c == quote {
                return Some(j + 1);
            }
            if c == b'\\' {
                // `\.`: `.` is not a line end
                let next = self.s[j + 1..].chars().next();
                match next {
                    None | Some('\n' | '\r' | '\u{2028}' | '\u{2029}') => break,
                    Some(ch) => j += 1 + ch.len_utf8(),
                }
            } else {
                j += 1;
            }
        }
        self.string_fails[which] = j;
        None
    }

    fn yaml(&mut self, p: usize) -> Option<usize> {
        if !self.s[p..].starts_with("---") {
            return None;
        }
        let b = self.blanks(p + 3);
        let nl = self.newline(b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        if body >= self.yaml_fails {
            return None;
        }
        let mut k = body + 1;
        while k < self.n {
            if matches!(self.t[k - 1], b'\n' | b'\r') && self.s[k..].starts_with("---") {
                if let Some(e) = self.closer(k + 3) {
                    return Some(e);
                }
            }
            k += 1;
        }
        if self.s[body..].starts_with("---") {
            if let Some(e) = self.closer(body + 3) {
                return Some(e);
            }
        }
        self.yaml_fails = body;
        None
    }

    fn directive(&mut self, p: usize) -> Option<usize> {
        if self.t.get(p + 2) != Some(&b'{') {
            return None;
        }
        let body = p + 3;
        if body >= self.directive_fails {
            return None;
        }
        let mut from = body;
        while let Some(x) = self.s[from..].find("}%%") {
            let k = from + x;
            if let Some(e) = self.closer(k + 3) {
                return Some(e);
            }
            from = k + 1;
        }
        self.directive_fails = body;
        None
    }

    /// the end of the rule that matches at `p` and its kind (`None` kind: skipped)
    fn scan(&mut self, p: usize) -> Option<(Option<K>, usize)> {
        let c = self.t[p];
        if c == b'c' {
            if let Some((k, e)) = self.header(p) {
                return Some((Some(k), e));
            }
        }
        if c == b'-' && self.s[p..].starts_with("-->") {
            return Some((Some(K::Arrow), p + 3));
        }
        if c == b':' {
            return Some((Some(K::Colon), p + 1));
        }
        if c == b'c' {
            for name in DOMAIN_NAMES {
                if self.s[p..].starts_with(name) {
                    return Some((Some(K::DomainName), p + name.len()));
                }
            }
        }
        if let Some((k, e)) = self.accessibility(p) {
            return Some((Some(k), e));
        }
        if c == b'"' || c == b'\'' {
            if let Some(e) = self.string(p, c) {
                return Some((Some(K::String), e));
            }
        }
        // WHITESPACE, NEWLINE, YAML, DIRECTIVE, SINGLE_LINE_COMMENT
        if c == b'\n' || c == b'\r' {
            return Some((Some(K::Newline), p + self.newline(p)));
        }
        if c == b' ' || c == b'\t' {
            return Some((None, self.blanks(p)));
        }
        if c == b'-' {
            return self.yaml(p).map(|e| (None, e));
        }
        if c == b'%' && self.t.get(p + 1) == Some(&b'%') {
            return match self.directive(p) {
                Some(e) => Some((None, e)),
                None => Some((None, self.line_end(p + 2))),
            };
        }
        None
    }
}

fn is_space_here(s: &str, q: usize) -> bool {
    is_space_at(s, q).is_some()
}

pub(crate) fn lex(s: &str) -> Vec<Tok> {
    let mut lx = Lexer { s, t: s.as_bytes(), n: s.len(), toks: Vec::with_capacity(s.len() / 8 + 8), string_fails: [0, 0], yaml_fails: usize::MAX, directive_fails: usize::MAX, brace_from: 0, brace_at: None };
    let mut p = 0;
    // the prepared text ends in the line break Mermaid appends, and its leading blanks are gone
    let mut error: Option<usize> = None;
    while p < lx.n {
        match lx.scan(p) {
            None => {
                if error.is_none() {
                    error = Some(p);
                }
                p += s[p..].chars().next().map_or(1, char::len_utf8);
            }
            Some((k, end)) => {
                if let Some(e) = error.take() {
                    lx.toks.push(Tok { k: K::Error, s: e as u32, e: p as u32 });
                }
                if let Some(k) = k {
                    lx.toks.push(Tok { k, s: p as u32, e: end as u32 });
                }
                p = end;
            }
        }
    }
    if let Some(e) = error {
        lx.toks.push(Tok { k: K::Error, s: e as u32, e: lx.n as u32 });
    }
    lx.toks.push(Tok { k: K::Eof, s: lx.n as u32, e: lx.n as u32 });
    lx.toks
}
