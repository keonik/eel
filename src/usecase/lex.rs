//! The use case lexer: the token rules of Mermaid 12's Chevrotain lexer as Mermaid 13 keeps them
//! (`diagram-usecase`'s `lexer.ts`), in its order and with its three modes (default, the JSON
//! object after `json Id@`, and the text of a `<<stereotype>>`). Where Chevrotain finds no rule
//! it skips a character and goes on; Mermaid then fails at that text, so this lexer returns an
//! error at the first such place. It reads the prepared text (see `prep.rs`) and writes
//! `(kind, start, end)` tokens; no token owns a string. Every scan is linear in the text.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum K {
    Newline,
    Comment,
    Eof,
    MarkdownString,
    UnclosedMarkdownString,
    AccDescrBlock,
    AccTitleLine,
    AccDescrLine,
    JsonDeclarationStart,
    JsonObjectLiteral,
    UnclosedJsonObjectLiteral,
    Usecase,
    Actor,
    SystemBoundary,
    End,
    Direction,
    Td,
    Tb,
    Bt,
    Lr,
    Rl,
    Note,
    For,
    Json,
    ClassDef,
    Class,
    Style,
    Include,
    Extend,
    True,
    False,
    Generalization,
    DependencyArrow,
    StereotypeStart,
    StereotypeEnd,
    StereotypeText,
    UnclosedStereotypeText,
    ClassSeparator,
    ForwardSolid,
    BackwardSolid,
    ForwardCircle,
    BackwardCircle,
    ForwardCross,
    BackwardCross,
    MarkerlessSolid,
    MetadataStart,
    At,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Comma,
    Colon,
    HashColor,
    PlainString,
    CssIdentifier,
    Identifier,
    Number,
    CssEscapedComma,
    Dash,
    Dot,
    Percent,
    CssPunctuation,
    LabelPunctuation,
    LabelSymbol,
}

impl K {
    /// a keyword: a `WORD` besides `Identifier`
    pub(crate) fn is_keyword(self) -> bool {
        (self as u8) >= K::Usecase as u8 && (self as u8) <= K::False as u8
    }
    /// v12's `WORD`: the keywords and `Identifier`
    pub(crate) fn is_word(self) -> bool {
        self.is_keyword() || self == K::Identifier
    }
    /// v12's `LABEL_TEXT`: what an unquoted label may hold
    pub(crate) fn is_label_text(self) -> bool {
        self.is_word()
            || matches!(
                self,
                K::Number | K::At | K::Comma | K::Colon | K::HashColor | K::CssIdentifier | K::CssEscapedComma | K::Dash | K::Dot | K::Percent | K::CssPunctuation | K::LabelPunctuation | K::LabelSymbol
            )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub kind: K,
    pub s: u32,
    pub e: u32,
}

const KEYWORDS: [(&str, K); 20] = [
    ("usecase-beta", K::Usecase),
    ("actor", K::Actor),
    ("systemBoundary", K::SystemBoundary),
    ("end", K::End),
    ("direction", K::Direction),
    ("TD", K::Td),
    ("TB", K::Tb),
    ("BT", K::Bt),
    ("LR", K::Lr),
    ("RL", K::Rl),
    ("note", K::Note),
    ("for", K::For),
    ("json", K::Json),
    ("classDef", K::ClassDef),
    ("class", K::Class),
    ("style", K::Style),
    ("include", K::Include),
    ("extend", K::Extend),
    ("true", K::True),
    ("false", K::False),
];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Default,
    Json,
    Stereotype,
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}
fn is_css_punct(c: u8) -> bool {
    matches!(c, b'!' | b'#' | b'$' | b'&' | b'*' | b'+' | b'/' | b'=' | b'?' | b'^' | b'_' | b'|' | b'~')
}
fn is_label_punct(c: u8) -> bool {
    matches!(c, b';' | b'<' | b'>' | b'\\' | b'`')
}
/// `[^\t\n\r -~]`: a `LabelSymbol` byte (every byte of a non-ASCII character counts)
fn is_symbol(c: u8) -> bool {
    !(c == b'\t' || c == b'\n' || c == b'\r' || (b' '..=b'~').contains(&c))
}

struct Lexer<'a> {
    s: &'a str,
    t: &'a [u8],
    n: usize,
    mode: Mode,
    kind: K,
    skip: bool,
    double_fails: usize,
    single_fails: usize,
    brace_from: usize,
    brace_at: Option<Option<usize>>,
}

pub(crate) fn lex(text: &str) -> Result<Vec<Tok>, String> {
    let mut l = Lexer { s: text, t: text.as_bytes(), n: text.len(), mode: Mode::Default, kind: K::Newline, skip: false, double_fails: 0, single_fails: 0, brace_from: 0, brace_at: None };
    let mut out: Vec<Tok> = Vec::with_capacity(text.len() / 4 + 8);
    let mut p = 0;
    while p < l.n {
        let Some(end) = l.scan(p) else {
            return Err(format!("Unexpected text at offset {p}"));
        };
        if !l.skip {
            out.push(Tok { kind: l.kind, s: p as u32, e: end as u32 });
        }
        l.enter();
        p = end;
    }
    out.push(Tok { kind: K::Eof, s: l.n as u32, e: l.n as u32 });
    Ok(out)
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> u8 {
        self.t.get(i).copied().unwrap_or(0)
    }

    fn m(&mut self, kind: K, end: usize) -> Option<usize> {
        self.kind = kind;
        self.skip = false;
        Some(end)
    }

    fn enter(&mut self) {
        if self.skip {
            return;
        }
        match self.kind {
            K::JsonDeclarationStart => self.mode = Mode::Json,
            K::StereotypeStart => self.mode = Mode::Stereotype,
            K::JsonObjectLiteral | K::UnclosedJsonObjectLiteral | K::StereotypeEnd | K::UnclosedStereotypeText => self.mode = Mode::Default,
            _ => {}
        }
    }

    fn scan(&mut self, p: usize) -> Option<usize> {
        match self.mode {
            Mode::Json => return self.json(p),
            Mode::Stereotype => return self.stereotype(p),
            Mode::Default => {}
        }
        let c = self.at(p);
        if is_blank(c) {
            let e = self.blanks(p);
            self.skip = true;
            return Some(e);
        }
        if c == b'"' && self.at(p + 1) == b'`' {
            return self.markdown(p);
        }
        if c == b'%' && self.at(p + 1) == b'%' && self.line_start(p) {
            let e = self.line_end(p + 2);
            return self.m(K::Comment, e);
        }
        if c == b'\n' {
            return self.m(K::Newline, p + 1);
        }
        if c.is_ascii_alphabetic() {
            if let Some(e) = self.letters(p, c) {
                return Some(e);
            }
        }
        if let Some(e) = self.operator(p, c) {
            return Some(e);
        }
        self.rest(p, c)
    }

    fn markdown(&mut self, p: usize) -> Option<usize> {
        match find(self.t, b"`\"", p + 2) {
            None => self.m(K::UnclosedMarkdownString, self.n),
            Some(i) => self.m(K::MarkdownString, i + 2),
        }
    }

    fn letters(&mut self, p: usize, c: u8) -> Option<usize> {
        let t = self.t;
        if c == b'a' && t[p..].starts_with(b"acc") && self.line_start(p) {
            if let Some(e) = self.accessibility(p) {
                return Some(e);
            }
        }
        if c == b'j' && t[p..].starts_with(b"json") {
            if let Some(e) = self.json_start(p + 4) {
                return self.m(K::JsonDeclarationStart, e);
            }
        }
        let end = self.word(p);
        if end == p + 7 && t[p..].starts_with(b"usecase") && t.get(end) != Some(&b'-') && crate::shared::prep::at_diagram_start(self.s, p) {
            return self.m(K::Usecase, end);
        }
        for (word, kind) in KEYWORDS {
            let w = word.as_bytes();
            let any_case = matches!(kind, K::Include | K::Extend);
            let hit = if any_case { t.len() >= p + w.len() && t[p..p + w.len()].eq_ignore_ascii_case(w) } else { t[p..].starts_with(w) };
            if !hit {
                continue;
            }
            let id = self.word(p);
            return if id - p > w.len() { self.m(K::Identifier, id) } else { self.m(kind, p + w.len()) };
        }
        None
    }

    fn accessibility(&mut self, p: usize) -> Option<usize> {
        let t = self.t;
        let descr = t[p..].starts_with(b"accDescr");
        if !descr && !t[p..].starts_with(b"accTitle") {
            return None;
        }
        let b = self.blanks(p + 8);
        let c = self.at(b);
        if descr && c == b'{' {
            if let Some(close) = self.brace(b + 1) {
                return self.m(K::AccDescrBlock, close + 1);
            }
        }
        if c != b':' {
            return None;
        }
        let e = self.line_end(b + 1);
        self.m(if descr { K::AccDescrLine } else { K::AccTitleLine }, e)
    }

    /// after `json`: `[\t ]+\w+[\t ]*@[\t ]*` before a `{`; its end
    fn json_start(&self, q: usize) -> Option<usize> {
        let a = self.blanks(q);
        if a == q {
            return None;
        }
        let b = self.word(a);
        if b == a {
            return None;
        }
        let at = self.blanks(b);
        if self.at(at) != b'@' {
            return None;
        }
        let e = self.blanks(at + 1);
        (self.at(e) == b'{').then_some(e)
    }

    fn operator(&mut self, p: usize, c: u8) -> Option<usize> {
        let c1 = self.at(p + 1);
        if c == b'-' && c1 == b'-' {
            return self.dash_operator(p);
        }
        if c == b'.' && c1 == b'.' && self.at(p + 2) == b'>' {
            return self.m(K::DependencyArrow, p + 3);
        }
        if c == b'<' && c1 == b'<' {
            return self.m(K::StereotypeStart, p + 2);
        }
        if c == b':' && c1 == b':' && self.at(p + 2) == b':' {
            return self.m(K::ClassSeparator, p + 3);
        }
        if c == b'<' && c1 == b'-' && self.at(p + 2) == b'-' {
            let e = self.dashes(p + 1);
            return self.m(K::BackwardSolid, e);
        }
        if (c == b'o' || c == b'x') && c1 == b'-' && self.at(p + 2) == b'-' {
            return self.m(if c == b'o' { K::BackwardCircle } else { K::BackwardCross }, p + 3);
        }
        if c == b'@' {
            return if c1 == b'{' { self.m(K::MetadataStart, p + 2) } else { self.m(K::At, p + 1) };
        }
        let k = match c {
            b'{' => K::LBrace,
            b'}' => K::RBrace,
            b'[' => K::LBracket,
            b']' => K::RBracket,
            b'(' => K::LParen,
            b')' => K::RParen,
            b',' => K::Comma,
            b':' => K::Colon,
            _ => return None,
        };
        self.m(k, p + 1)
    }

    fn dash_operator(&mut self, p: usize) -> Option<usize> {
        if self.at(p + 2) == b'|' && self.at(p + 3) == b'>' {
            return self.m(K::Generalization, p + 4);
        }
        let d = self.dashes(p);
        if self.at(d) == b'>' {
            return self.m(K::ForwardSolid, d + 1);
        }
        match self.at(p + 2) {
            b'o' => self.m(K::ForwardCircle, p + 3),
            b'x' => self.m(K::ForwardCross, p + 3),
            _ => self.m(K::MarkerlessSolid, d),
        }
    }

    fn rest(&mut self, p: usize, c: u8) -> Option<usize> {
        if c == b'#' && self.at(p + 1).is_ascii_hexdigit() {
            let mut e = p + 1;
            while self.at(e).is_ascii_hexdigit() {
                e += 1;
            }
            return self.m(K::HashColor, e);
        }
        if c == b'"' || c == b'\'' {
            return self.string(p, c);
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            if let Some(e) = self.css(p) {
                return self.m(K::CssIdentifier, e);
            }
        }
        if is_word(c) {
            let id = self.word(p);
            let num = if c.is_ascii_digit() { self.number(p) } else { 0 };
            return if num > id { self.m(K::Number, num) } else { self.m(K::Identifier, id) };
        }
        if c == b'.' && self.at(p + 1).is_ascii_digit() {
            let e = self.number(p);
            return self.m(K::Number, e);
        }
        if c == b'\\' && self.at(p + 1) == b',' {
            return self.m(K::CssEscapedComma, p + 2);
        }
        match c {
            b'-' => return self.m(K::Dash, p + 1),
            b'.' => return self.m(K::Dot, p + 1),
            b'%' => return self.m(K::Percent, p + 1),
            _ => {}
        }
        if is_css_punct(c) {
            return self.m(K::CssPunctuation, p + 1);
        }
        if is_label_punct(c) {
            return self.m(K::LabelPunctuation, p + 1);
        }
        if is_symbol(c) {
            let mut e = p + 1;
            while e < self.n && is_symbol(self.t[e]) {
                e += 1;
            }
            return self.m(K::LabelSymbol, e);
        }
        None
    }

    fn string(&mut self, p: usize, quote: u8) -> Option<usize> {
        let double = quote == b'"';
        if p < if double { self.double_fails } else { self.single_fails } {
            return None;
        }
        let mut j = p + 1;
        while j < self.n {
            let c = self.t[j];
            if c == quote {
                return self.m(K::PlainString, j + 1);
            }
            if c == b'\n' {
                break;
            }
            j += 1;
        }
        if double {
            self.double_fails = j;
        } else {
            self.single_fails = j;
        }
        None
    }

    /// `[A-Z_a-z]\w*(?:-\w+)+`
    fn css(&self, p: usize) -> Option<usize> {
        let mut e = self.word(p);
        let mut parts = 0;
        while self.at(e) == b'-' && is_word(self.at(e + 1)) {
            e = self.word(e + 1);
            parts += 1;
        }
        (parts > 0).then_some(e)
    }

    fn number(&self, p: usize) -> usize {
        let mut e = p;
        while self.at(e).is_ascii_digit() {
            e += 1;
        }
        if self.at(e) == b'.' && self.at(e + 1).is_ascii_digit() {
            e += 1;
            while self.at(e).is_ascii_digit() {
                e += 1;
            }
        }
        while self.at(e).is_ascii_alphabetic() {
            e += 1;
        }
        e
    }

    fn json(&mut self, p: usize) -> Option<usize> {
        let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
        for i in p..self.n {
            let c = self.t[i];
            if quoted {
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == b'"' {
                    quoted = false;
                }
                continue;
            }
            match c {
                b'"' => quoted = true,
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.m(K::JsonObjectLiteral, i + 1);
                    }
                }
                _ => {}
            }
        }
        self.m(K::UnclosedJsonObjectLiteral, self.n)
    }

    fn stereotype(&mut self, p: usize) -> Option<usize> {
        if self.at(p) == b'>' && self.at(p + 1) == b'>' {
            return self.m(K::StereotypeEnd, p + 2);
        }
        let mut j = p;
        let mut blank = true;
        while j < self.n {
            let c = self.t[j];
            if c == b'\n' {
                break;
            }
            if c == b'>' && self.at(j + 1) == b'>' {
                if !blank {
                    return self.m(K::StereotypeText, j);
                }
                break;
            }
            if c >= 0x80 {
                let ch = self.s[j..].chars().next().unwrap();
                if !crate::shared::yaml::is_js_space(ch) {
                    blank = false;
                }
                j += ch.len_utf8();
                continue;
            }
            if !js_space_byte(c) {
                blank = false;
            }
            j += 1;
        }
        let e = self.line_end(p);
        if e > p { self.m(K::UnclosedStereotypeText, e) } else { None }
    }

    fn line_start(&self, p: usize) -> bool {
        for i in (0..p).rev() {
            let c = self.t[i];
            if c == b'\n' {
                return true;
            }
            if !is_blank(c) {
                return false;
            }
        }
        true
    }

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_blank(self.t[j]) {
            j += 1;
        }
        j
    }

    fn word(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && is_word(self.t[j]) {
            j += 1;
        }
        j
    }

    fn dashes(&self, q: usize) -> usize {
        let mut j = q;
        while self.at(j) == b'-' {
            j += 1;
        }
        j
    }

    fn line_end(&self, q: usize) -> usize {
        find(self.t, b"\n", q).unwrap_or(self.n)
    }

    /// the first `}` at or after `q`; one search serves every start before what it found
    fn brace(&mut self, q: usize) -> Option<usize> {
        if let Some(at) = self.brace_at {
            if q >= self.brace_from && at.is_none_or(|a| q <= a) {
                return at;
            }
        }
        self.brace_from = q;
        let r = find(self.t, b"}", q);
        self.brace_at = Some(r);
        r
    }
}

/// bytes that are JS whitespace in the stereotype scan (`\s`, ASCII part; a non-ASCII space
/// inside a stereotype is handled by the caller of the text, as JS `\S` would see it)
fn js_space_byte(c: u8) -> bool {
    matches!(c, b' ' | 9..=13)
}

fn find(t: &[u8], pat: &[u8], from: usize) -> Option<usize> {
    if from > t.len() {
        return None;
    }
    if pat.len() == 1 {
        return t[from..].iter().position(|&b| b == pat[0]).map(|i| i + from);
    }
    t[from..].windows(pat.len()).position(|w| w == pat).map(|i| i + from)
}
