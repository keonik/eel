//! The lexer: the token rules of Mermaid's Chevrotain lexer for `wardley-beta` (built from
//! `wardley.langium` and `common.langium`), in its order. The first rule that matches wins and
//! no keyword gives way to a longer name (`notebook` is `note` and the name `book`). Where no
//! rule matches, one `Error` token covers the characters up to the next offset where one does.
//! Comments, directives, `---` blocks and blanks are skipped (they are trivia).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum K {
    Newline,
    Eof,
    Error,
    LBracket,
    Comma,
    RBracket,
    At,
    Slash,
    LParen,
    RParen,
    Dash,
    LBrace,
    RBrace,
    Decimal,
    Arrow,
    LinkPort,
    LinkArrow,
    LinkLabel,
    Strategy,
    WardleyBeta,
    Size,
    Evolution,
    Anchor,
    Component,
    Label,
    Inertia,
    Evolve,
    Pipeline,
    Note,
    Annotations,
    Annotation,
    Accelerator,
    Deaccelerator,
    Name,
    AccDescr,
    AccTitle,
    Title,
    Int,
    String,
    Id,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub k: K,
    pub s: u32,
    pub e: u32,
}

const KEYWORDS: [(&str, K); 13] = [
    ("size", K::Size),
    ("evolution", K::Evolution),
    ("anchor", K::Anchor),
    ("component", K::Component),
    ("label", K::Label),
    ("inertia", K::Inertia),
    ("evolve", K::Evolve),
    ("pipeline", K::Pipeline),
    ("note", K::Note),
    ("annotations", K::Annotations),
    ("annotation", K::Annotation),
    ("accelerator", K::Accelerator),
    ("deaccelerator", K::Deaccelerator),
];
const STRATEGIES: [&str; 4] = ["build", "buy", "outsource", "market"];

fn is_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}
fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}
fn is_name_char(c: u8) -> bool {
    is_letter(c) || c.is_ascii_digit() || c == b'_' || c == b'(' || c == b')' || c == b'&'
}

struct Lexer<'a> {
    t: &'a str,
    b: &'a [u8],
    n: usize,
    out: Vec<Tok>,
    kind: Option<K>,
    string_fails: [usize; 2],
    yaml_fails: usize,
    directive_fails: usize,
    brace_from: usize,
    brace_at: isize,
}

/// the length in bytes of the JS `\s` character at `q`, or 0
fn js_space_len(t: &str, q: usize) -> usize {
    match t.get(q..).and_then(|r| r.chars().next()) {
        Some(c) if crate::shared::yaml::is_js_space(c) => c.len_utf8(),
        _ => 0,
    }
}

impl<'a> Lexer<'a> {
    fn spaces(&self, mut q: usize) -> usize {
        while q < self.n {
            let l = js_space_len(self.t, q);
            if l == 0 {
                break;
            }
            q += l;
        }
        q
    }
    fn blanks(&self, mut q: usize) -> usize {
        while q < self.n && is_blank(self.b[q]) {
            q += 1;
        }
        q
    }
    fn digits(&self, mut q: usize) -> usize {
        while q < self.n && self.b[q].is_ascii_digit() {
            q += 1;
        }
        q
    }
    fn line_end(&self, mut q: usize) -> usize {
        while q < self.n && self.b[q] != b'\n' && self.b[q] != b'\r' {
            q += 1;
        }
        q
    }
    /// `[^\n\r]*?(?=%%)|[^\n\r]*`
    fn line_tail(&self, mut q: usize) -> usize {
        while q < self.n {
            let c = self.b[q];
            if c == b'\n' || c == b'\r' || (c == b'%' && self.b.get(q + 1) == Some(&b'%')) {
                break;
            }
            q += 1;
        }
        q
    }
    fn m(&mut self, k: K, end: usize) -> isize {
        self.kind = Some(k);
        end as isize
    }
    fn skip(&mut self, end: usize) -> isize {
        self.kind = None;
        end as isize
    }
    fn newline(&self, q: usize) -> usize {
        match self.b.get(q) {
            Some(b'\n') => 1,
            Some(b'\r') => {
                if self.b.get(q + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                }
            }
            _ => 0,
        }
    }
    fn closer(&self, q: usize) -> isize {
        let nl = self.newline(q);
        if nl > 0 {
            return (q + nl) as isize;
        }
        if q >= self.n || js_space_len(self.t, q) > 0 {
            return q as isize;
        }
        -1
    }

    fn scan(&mut self, p: usize) -> isize {
        let c = self.b[p];
        let mut e = self.symbols(p, c);
        if e < 0 {
            e = self.words(p);
        }
        if e < 0 && is_letter(c) {
            e = self.name(p);
        }
        if e < 0 && is_blank(c) {
            let b = self.blanks(p);
            e = self.skip(b);
        }
        if e < 0 {
            e = self.accessibility_at(p);
        }
        if e < 0 {
            e = self.common(p, c);
        }
        e
    }

    fn symbols(&mut self, p: usize, c: u8) -> isize {
        let k = match c {
            b'[' => Some(K::LBracket),
            b',' => Some(K::Comma),
            b']' => Some(K::RBracket),
            b'@' => Some(K::At),
            b'/' => Some(K::Slash),
            b'(' => Some(K::LParen),
            b')' => Some(K::RParen),
            b'{' => Some(K::LBrace),
            b'}' => Some(K::RBrace),
            _ => None,
        };
        if let Some(k) = k {
            return self.m(k, p + 1);
        }
        match c {
            b'-' => self.dash(p),
            b'0'..=b'9' => self.decimal(p),
            b'+' => self.plus(p),
            b'>' => self.m(K::LinkArrow, p + 1),
            b';' if p + 1 < self.n && !matches!(self.b[p + 1], b'\n' | b'\r') => {
                let e = self.line_end(p + 1);
                self.m(K::LinkLabel, e)
            }
            _ => -1,
        }
    }

    fn common(&mut self, p: usize, c: u8) -> isize {
        let mut e = -1;
        if c.is_ascii_digit() {
            e = self.int(p);
        }
        if e < 0 && (c == b'"' || c == b'\'') {
            e = self.string(p, c);
        }
        if e < 0 && is_word(c) {
            let end = self.id_end(p);
            e = self.m(K::Id, end);
        }
        if e < 0 && (c == b'\n' || c == b'\r') {
            let l = self.newline(p);
            e = self.m(K::Newline, p + l);
        }
        if e < 0 && c == b'%' && self.b.get(p + 1) == Some(&b'%') {
            e = self.directive_or_comment(p);
        }
        e
    }

    /// `[\w]([-\w]*\w)?` from `p`
    fn id_end(&self, p: usize) -> usize {
        let mut j = p + 1;
        let mut end = j;
        while j < self.n {
            let c = self.b[j];
            if is_word(c) {
                j += 1;
                end = j;
            } else if c == b'-' {
                j += 1;
            } else {
                break;
            }
        }
        end
    }

    fn dash(&mut self, p: usize) -> isize {
        let t = self.t;
        if self.b.get(p + 1) == Some(&b'>') {
            return self.m(K::Arrow, p + 2);
        }
        if t[p + 1..].starts_with("->") {
            return self.m(K::LinkArrow, p + 3);
        }
        if t[p + 1..].starts_with(".->") {
            return self.m(K::LinkArrow, p + 4);
        }
        let e = self.yaml(p);
        if e >= 0 {
            return e;
        }
        self.m(K::Dash, p + 1)
    }

    fn decimal(&mut self, p: usize) -> isize {
        let d = self.digits(p);
        if self.b.get(d) != Some(&b'.') || !self.b.get(d + 1).is_some_and(|c| c.is_ascii_digit()) {
            return -1;
        }
        let e = self.digits(d + 1);
        self.m(K::Decimal, e)
    }

    fn plus(&mut self, p: usize) -> isize {
        match self.b.get(p + 1).copied() {
            Some(b'<') => {
                let e = if self.b.get(p + 2) == Some(&b'>') { p + 3 } else { p + 2 };
                self.m(K::LinkPort, e)
            }
            Some(b'>') => self.m(K::LinkPort, p + 2),
            Some(b'\'') => {
                let Some(q) = self.t[p + 2..].find('\'').map(|x| x + p + 2) else { return -1 };
                match self.b.get(q + 1) {
                    Some(b'<') => {
                        let e = if self.b.get(q + 2) == Some(&b'>') { q + 3 } else { q + 2 };
                        self.m(K::LinkArrow, e)
                    }
                    Some(b'>') => self.m(K::LinkArrow, q + 2),
                    _ => -1,
                }
            }
            _ => -1,
        }
    }

    fn words(&mut self, p: usize) -> isize {
        let rest = &self.t[p..];
        for w in STRATEGIES {
            if rest.starts_with(w) {
                return self.m(K::Strategy, p + w.len());
            }
        }
        if rest.starts_with("wardley-beta") {
            return self.m(K::WardleyBeta, p + 12);
        }
        if crate::diagrams::word(rest, "wardley") && crate::shared::prep::at_diagram_start(self.t, p) {
            return self.m(K::WardleyBeta, p + 7);
        }
        for (w, k) in KEYWORDS {
            if rest.starts_with(w) {
                return self.m(k, p + w.len());
            }
        }
        -1
    }

    fn name_chars(&self, mut j: usize) -> usize {
        while j < self.n {
            let c = self.b[j];
            if is_name_char(c) || (c == b'-' && self.b.get(j + 1) != Some(&b'>')) {
                j += 1;
            } else {
                break;
            }
        }
        j
    }

    fn name(&mut self, p: usize) -> isize {
        let rest = &self.t[p..];
        if rest.starts_with("accTitle") || rest.starts_with("accDescr") {
            return -1;
        }
        if rest.starts_with("title") && js_space_len(self.t, p + 5) > 0 {
            return -1;
        }
        let mut end = self.name_chars(p + 1);
        loop {
            let b = self.blanks(end);
            let c = self.b.get(b).copied().unwrap_or(0);
            if b == end || !(is_letter(c) || c == b'(') {
                break;
            }
            end = self.name_chars(b + 1);
        }
        self.m(K::Name, end)
    }

    fn int(&mut self, p: usize) -> isize {
        if self.b[p] == b'0' {
            return self.m(K::Int, p + 1);
        }
        let d = self.digits(p);
        if self.b.get(d) != Some(&b'.') {
            return self.m(K::Int, d);
        }
        if d - p >= 2 { self.m(K::Int, d - 1) } else { -1 }
    }

    fn string(&mut self, p: usize, q: u8) -> isize {
        let idx = (q == b'\'') as usize;
        if p < self.string_fails[idx] {
            return -1;
        }
        let mut j = p + 1;
        while j < self.n {
            let c = self.b[j];
            if c == q {
                return self.m(K::String, j + 1);
            }
            if c == b'\\' {
                if j + 1 >= self.n || matches!(self.b[j + 1], b'\n' | b'\r') || self.is_ls_ps(j + 1) {
                    break;
                }
                // skip the escaped character, whole
                j += 1 + self.t[j + 1..].chars().next().map_or(1, |c| c.len_utf8());
            } else {
                j += 1;
            }
        }
        self.string_fails[idx] = j;
        -1
    }

    fn is_ls_ps(&self, j: usize) -> bool {
        self.t[j..].starts_with('\u{2028}') || self.t[j..].starts_with('\u{2029}')
    }

    fn accessibility_at(&mut self, q: usize) -> isize {
        let rest = &self.t[q..];
        if rest.starts_with("accDescr") {
            let e = self.acc_descr(q + 8);
            if e >= 0 {
                return self.m(K::AccDescr, e as usize);
            }
        }
        if rest.starts_with("accTitle") {
            let r = self.blanks(q + 8);
            if self.b.get(r) == Some(&b':') {
                let e = self.line_tail(r + 1);
                return self.m(K::AccTitle, e);
            }
        }
        if rest.starts_with("title") {
            let r = q + 5;
            let e = if self.b.get(r).is_some_and(|&c| is_blank(c)) { self.line_tail(r + 1) } else { r };
            return self.m(K::Title, e);
        }
        -1
    }

    fn acc_descr(&mut self, r: usize) -> isize {
        let colon = self.blanks(r);
        if self.b.get(colon) == Some(&b':') {
            return self.line_tail(colon + 1) as isize;
        }
        let b = self.spaces(r);
        if self.b.get(b) != Some(&b'{') {
            return -1;
        }
        let close = self.brace(b + 1);
        if close < 0 { -1 } else { close + 1 }
    }

    fn brace(&mut self, q: usize) -> isize {
        let at = self.brace_at;
        if at != -2 && q >= self.brace_from && (at == -1 || q as isize <= at) {
            return at;
        }
        self.brace_from = q;
        self.brace_at = self.t[q.min(self.n)..].find('}').map_or(-1, |x| (x + q) as isize);
        self.brace_at
    }

    fn yaml(&mut self, p: usize) -> isize {
        if !self.t[p..].starts_with("---") {
            return -1;
        }
        let b = self.blanks(p + 3);
        let nl = self.newline(b);
        if nl == 0 {
            return -1;
        }
        let body = b + nl;
        if body >= self.yaml_fails {
            return -1;
        }
        let mut k = body + 1;
        while k < self.n {
            if matches!(self.b[k - 1], b'\n' | b'\r') && self.t[k..].starts_with("---") {
                let e = self.closer(k + 3);
                if e >= 0 {
                    return self.skip(e as usize);
                }
            }
            k += 1;
        }
        let e = if self.t[body..].starts_with("---") { self.closer(body + 3) } else { -1 };
        if e >= 0 {
            return self.skip(e as usize);
        }
        self.yaml_fails = body;
        -1
    }

    fn directive_or_comment(&mut self, p: usize) -> isize {
        if self.b.get(p + 2) == Some(&b'{') {
            let body = p + 3;
            if body < self.directive_fails {
                let mut from = body;
                while let Some(x) = self.t.get(from..).and_then(|r| r.find("}%%")) {
                    let k = from + x;
                    let e = self.closer(k + 3);
                    if e >= 0 {
                        return self.skip(e as usize);
                    }
                    from = k + 1;
                }
                self.directive_fails = body;
            }
        }
        let e = self.line_end(p + 2);
        self.skip(e)
    }
}

/// Lex the prepared text (with its appended line break). The tokens are the significant ones;
/// the parser reads `Eof` past the last.
pub(crate) fn lex(text: &str) -> Vec<Tok> {
    let n = text.len();
    let mut lx = Lexer { t: text, b: text.as_bytes(), n, out: Vec::with_capacity(n / 4 + 8), kind: None, string_fails: [0, 0], yaml_fails: usize::MAX, directive_fails: usize::MAX, brace_from: 0, brace_at: -2 };
    let mut p = 0;
    let mut error: Option<usize> = None;
    while p < n {
        let e = lx.scan(p);
        if e < 0 {
            if error.is_none() {
                error = Some(p);
            }
            p += text[p..].chars().next().map_or(1, |c| c.len_utf8());
            continue;
        }
        if let Some(s) = error.take() {
            lx.out.push(Tok { k: K::Error, s: s as u32, e: p as u32 });
        }
        if let Some(k) = lx.kind {
            lx.out.push(Tok { k, s: p as u32, e: e as u32 });
        }
        p = e as usize;
    }
    if let Some(s) = error.take() {
        lx.out.push(Tok { k: K::Error, s: s as u32, e: n as u32 });
    }
    lx.out
}
