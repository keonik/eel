//! The flowchart lexer: the start conditions and rules of Mermaid 13's own (`diagram-flowchart`'s
//! `lexer.ts` over the flow family's `flow-lexer.ts`, which are checked token by token against
//! the jison lexer of Mermaid 12). Rules are tried in jison's order and the first match wins.
//! It reads bytes of the prepared text (see `prep.rs`) and writes `(kind, start, end)` tokens;
//! no token owns a string. Every scan is linear in the text it consumes: the lookups that jison
//! writes as `.*direction…` and `\s*` before a link are cached the way Mermaid's lexer caches
//! them.

use crate::shared::yaml::is_js_space;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum K {
    /// the end of the token stream
    Eos,
    Newline,
    Str,
    MdStr,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    ShapeData,
    ShapeDataEnd,
    CallbackName,
    CallbackArgs,
    Style,
    Default,
    LinkStyle,
    Interpolate,
    ClassDef,
    Class,
    Href,
    Click,
    Graph,
    Subgraph,
    End,
    LinkTarget,
    NoDir,
    Dir,
    DirectionTB,
    DirectionBT,
    DirectionRL,
    DirectionLR,
    DirectionTD,
    LinkId,
    Num,
    Brkt,
    StyleSeparator,
    Colon,
    Amp,
    Semi,
    Comma,
    Mult,
    Link,
    StartLink,
    EdgeText,
    EllipseEnd,
    Text,
    EllipseStart,
    StadiumEnd,
    StadiumStart,
    SubroutineEnd,
    SubroutineStart,
    VertexWithPropsStart,
    TagEnd,
    CylinderEnd,
    CylinderStart,
    DoubleCircleEnd,
    DoubleCircleStart,
    TrapEnd,
    InvTrapEnd,
    TrapStart,
    InvTrapStart,
    TagStart,
    Up,
    Sep,
    Down,
    NodeString,
    Minus,
    UnicodeText,
    Pipe,
    PE,
    PS,
    SQE,
    SQS,
    DiamondStop,
    DiamondStart,
    Space,
    Eof,
    Embed,
    EmbedOpen,
    EmbedBody,
    EmbedEnd,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub k: K,
    pub s: u32,
    pub e: u32,
}

const INITIAL: u8 = 0;
const STRING: u8 = 1;
const MD_STRING: u8 = 2;
const ACC_TITLE: u8 = 3;
const ACC_DESCR: u8 = 4;
const ACC_ML: u8 = 5;
const DIR: u8 = 6;
const TEXT: u8 = 7;
const ELLIPSE: u8 = 8;
const TRAP: u8 = 9;
const EDGE: u8 = 10;
const THICK: u8 = 11;
const DOTTED: u8 = 12;
const CLICK: u8 = 13;
const CBNAME: u8 = 14;
const CBARGS: u8 = 15;
const SDATA: u8 = 16;
const SDSTR: u8 = 17;

const NONE: usize = usize::MAX;

const fn node_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'!' | b'"' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'.' | b'`' | b'?' | b'\\' | b'_' | b'/')
}

const KEYWORD_START: u8 = 1;
const PUNCT_START: u8 = 2;
const BLANKISH: u8 = 4;
const NODE: u8 = 8;

/// what each byte can start (or is): the dispatch of `initial`, and the characters of an id
static CLASS: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        let mut c = 0;
        if keyword_start(b) {
            c |= KEYWORD_START;
        }
        if punct_start(b) {
            c |= PUNCT_START;
        }
        if b >= 0x80 || b == b' ' || (b >= 9 && b <= 13) {
            c |= BLANKISH;
        }
        if node_char(b) {
            c |= NODE;
        }
        t[i] = c;
        i += 1;
    }
    t
};

#[inline(always)]
fn is_node(b: u8) -> bool {
    CLASS[b as usize] & NODE != 0
}
#[inline]
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
#[inline]
fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}
#[inline]
fn is_nl(b: u8) -> bool {
    b == b'\n' || b == b'\r'
}
#[inline]
fn is_text_stop(b: u8) -> bool {
    matches!(b, b'[' | b']' | b'(' | b')' | b'{' | b'}' | b'|')
}
#[inline]
fn is_trap_stop(b: u8) -> bool {
    matches!(b, b'\\' | b'[' | b']' | b'(' | b')' | b'{' | b'}' | b'/')
}
#[inline]
fn is_ellipse_stop(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}')
}
#[inline]
fn is_link_id_stop(b: u8) -> bool {
    matches!(b, b'[' | b']' | b'(' | b')' | b'{' | b'}' | b'|')
}
const fn keyword_start(b: u8) -> bool {
    matches!(b, b'a' | b'@' | b'c' | b'"' | b'h' | b'_' | b's' | b'd' | b'l' | b'i' | b'f' | b'g' | b'e')
}
const fn punct_start(b: u8) -> bool {
    b.is_ascii_digit() || matches!(b, b'#' | b':' | b'&' | b';' | b',' | b'*' | b'^' | b'x' | b'o' | b'.' | b'<' | b'-' | b'=' | b'~' | b'[' | b'(' | b'|' | b'{' | b'>' | b'\\' | b'v')
}

fn is_unicode_letter(c: char) -> bool {
    let c = c as u32;
    if !(0xaa..=0xffdc).contains(&c) {
        return false;
    }
    LETTERS.binary_search_by(|&(lo, hi)| if c < lo { std::cmp::Ordering::Greater } else if c > hi { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }).is_ok()
}

pub(crate) struct Lexer<'a> {
    s: &'a str,
    t: &'a [u8],
    /// length of the text and of the text with its appended line break
    len: usize,
    n: usize,
    p: usize,
    state: u8,
    stack: Vec<u8>,
    toks: Vec<Tok>,
    first_graph: bool,
    // memos that keep the scans linear
    dir_next: usize,
    at_next: usize,
    line_end_at: usize,
    dir_failed: usize,
    run_end: usize,
    run_at: usize,
    ws_from: usize,
    ws_to: usize,
    embed_brace: usize,
}

pub(crate) fn lex(s: &str) -> Result<Vec<Tok>, String> {
    if s.len() >= u32::MAX as usize {
        return Err("the diagram text is too large".into());
    }
    let mut lx = Lexer {
        s,
        t: s.as_bytes(),
        len: s.len() - 1,
        n: s.len(),
        p: 0,
        state: INITIAL,
        stack: Vec::new(),
        toks: Vec::with_capacity(s.len() / 4 + 8),
        first_graph: true,
        dir_next: NONE,
        at_next: NONE,
        line_end_at: NONE,
        dir_failed: 0,
        run_end: 0,
        run_at: NONE,
        ws_from: NONE,
        ws_to: NONE,
        embed_brace: NONE,
    };
    lx.dir_next = s.find("direction").unwrap_or(NONE);
    lx.at_next = s.find('@').unwrap_or(NONE);
    lx.run()?;
    Ok(lx.toks)
}

impl<'a> Lexer<'a> {
    #[inline]
    fn at(&self, i: usize) -> u8 {
        self.t.get(i).copied().unwrap_or(0)
    }

    /// byte length of the JS whitespace character at `i`, or 0
    #[inline(always)]
    fn sp(&self, i: usize) -> usize {
        match self.t.get(i) {
            Some(&b) if b < 0x80 => (b == b' ' || (9..=13).contains(&b)) as usize,
            Some(_) => self.sp_wide(i),
            None => 0,
        }
    }

    #[cold]
    fn sp_wide(&self, i: usize) -> usize {
        match self.s.get(i..).and_then(|r| r.chars().next()) {
            Some(c) if is_js_space(c) => c.len_utf8(),
            _ => 0,
        }
    }

    /// UTF-8 length of the character starting at `i`
    #[inline]
    fn clen(&self, i: usize) -> usize {
        match self.at(i) {
            0..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            _ => 4,
        }
    }

    fn run(&mut self) -> Result<(), String> {
        // v12 trimmed the text before lexing it
        while self.p < self.len && self.sp(self.p) > 0 {
            self.p += self.sp(self.p);
        }
        while self.p < self.n {
            let before = self.p;
            let c = self.t[self.p];
            if !self.step(c) || self.p == before {
                return Err(format!("Unexpected character at offset {before}"));
            }
        }
        // jison's <<EOF>> in states whose value rule matches the empty string
        let kind = match self.state {
            ACC_TITLE => Some(K::AccTitleValue),
            ACC_DESCR => Some(K::AccDescrValue),
            ACC_ML => Some(K::AccDescrMultilineValue),
            CLICK => Some(K::Click),
            CBNAME => Some(K::CallbackName),
            CBARGS => Some(K::CallbackArgs),
            _ => None,
        };
        if let Some(k) = kind {
            self.push(k, self.len, self.len);
        }
        if self.state == INITIAL {
            self.push(K::Eof, self.len, self.len);
        }
        Ok(())
    }

    #[inline]
    fn push(&mut self, k: K, s: usize, e: usize) {
        self.toks.push(Tok { k, s: s as u32, e: e as u32 });
    }

    /// write the token `[s, end)` (clipped to the text without its appended line break)
    #[inline]
    fn emit(&mut self, k: K, s: usize, end: usize) {
        let a = s.min(self.len);
        let last = end.min(self.len);
        let b = if last > s { last } else { a };
        self.push(k, a, b);
        self.p = end;
    }

    #[inline]
    fn token(&mut self, k: K, length: usize) -> bool {
        self.emit(k, self.p, self.p + length);
        true
    }

    #[inline]
    fn push_state(&mut self, st: u8) {
        self.stack.push(self.state);
        self.state = st;
    }

    #[inline]
    fn pop_state(&mut self) {
        self.state = self.stack.pop().unwrap_or(INITIAL);
    }

    fn open(&mut self, st: u8, k: K, length: usize) -> bool {
        self.push_state(st);
        self.token(k, length)
    }

    /// `ch` at or after `start`, else the end
    fn find(&self, ch: u8, start: usize) -> usize {
        if start >= self.n {
            return self.n;
        }
        self.t[start..].iter().position(|&b| b == ch).map_or(self.n, |p| start + p)
    }

    /// first character after any run of whitespace starting at q
    fn skip_ws(&mut self, q: usize) -> usize {
        if self.ws_from != NONE && q >= self.ws_from && q <= self.ws_to {
            return self.ws_to;
        }
        let mut j = q;
        if self.sp(q) > 0 {
            loop {
                let l = self.sp(j);
                if l == 0 {
                    break;
                }
                j += l;
            }
            self.ws_from = q;
            self.ws_to = j;
        }
        j
    }

    /// the (start of the) last blank of the run at `q`
    fn blank_run_end(&self, q: usize) -> usize {
        let mut j = q;
        loop {
            let next = j + self.sp(j).max(1);
            if next < self.n && self.sp(next) > 0 {
                j = next;
            } else {
                return j;
            }
        }
    }

    fn entity_at(&self, q: usize) -> bool {
        // `#\w+;`
        let mut j = q + 1;
        while is_word(self.at(j)) {
            j += 1;
        }
        j > q + 1 && self.at(j) == b';'
    }

    fn kw(&self, word: &str) -> bool {
        self.s[self.p..].starts_with(word) && !is_word(self.at(self.p + word.len()))
    }

    fn link_char(&mut self, q: usize) -> u8 {
        let j = self.skip_ws(q);
        let d = self.at(j);
        if matches!(d, b'x' | b'o' | b'<') {
            self.at(j + 1)
        } else {
            d
        }
    }

    // `\s*[xo<]?` and then `ch ch+` and a terminator in `[ch x o >]`, then `\s*`
    fn m_link(&mut self, q: usize, ch: u8) -> Option<usize> {
        let mut i = self.skip_ws(q);
        if matches!(self.at(i), b'x' | b'o' | b'<') {
            i += 1;
        }
        if self.at(i) != ch || self.at(i + 1) != ch {
            return None;
        }
        let mut j = i + 2;
        while self.at(j) == ch {
            j += 1;
        }
        let end = if matches!(self.at(j), b'x' | b'o' | b'>') {
            j + 1
        } else if j - i >= 3 {
            j
        } else {
            return None;
        };
        Some(self.skip_ws(end))
    }

    // `\s*[xo<]?` `ch ch` `\s*`
    fn m_start(&mut self, q: usize, ch: u8) -> Option<usize> {
        let mut i = self.skip_ws(q);
        if matches!(self.at(i), b'x' | b'o' | b'<') {
            i += 1;
        }
        if self.at(i) != ch || self.at(i + 1) != ch {
            return None;
        }
        Some(self.skip_ws(i + 2))
    }

    // `\s*[xo<]?-?\.+-[xo>]?\s*`
    fn m_dotted(&mut self, q: usize) -> Option<usize> {
        let mut i = self.skip_ws(q);
        if matches!(self.at(i), b'x' | b'o' | b'<') {
            i += 1;
        }
        if self.at(i) == b'-' {
            i += 1;
        }
        if self.at(i) != b'.' {
            return None;
        }
        let mut j = i;
        while self.at(j) == b'.' {
            j += 1;
        }
        if self.at(j) != b'-' {
            return None;
        }
        j += 1;
        if matches!(self.at(j), b'x' | b'o' | b'>') {
            j += 1;
        }
        Some(self.skip_ws(j))
    }

    // `\s*[xo<]?-\.\s*`
    fn m_dotted_start(&mut self, q: usize) -> Option<usize> {
        let mut i = self.skip_ws(q);
        if matches!(self.at(i), b'x' | b'o' | b'<') {
            i += 1;
        }
        if self.at(i) == b'-' && self.at(i + 1) == b'.' {
            Some(self.skip_ws(i + 2))
        } else {
            None
        }
    }

    // `\s*~~~+\s*`
    fn m_invis(&mut self, q: usize) -> Option<usize> {
        let i = self.skip_ws(q);
        let mut j = i;
        while self.at(j) == b'~' {
            j += 1;
        }
        if j - i >= 3 {
            Some(self.skip_ws(j))
        } else {
            None
        }
    }

    fn invis_ahead(&mut self, q: usize) -> bool {
        let j = self.skip_ws(q);
        self.at(j) == b'~'
    }

    fn invis_link(&mut self) -> bool {
        let p = self.p;
        if !self.invis_ahead(p) {
            return false;
        }
        match self.m_invis(p) {
            Some(e) => {
                self.emit(K::Link, p, e);
                true
            }
            None => false,
        }
    }

    fn step(&mut self, c: u8) -> bool {
        match self.state {
            INITIAL => self.initial(c),
            STRING => self.string(c),
            MD_STRING => self.md_string(c),
            ACC_TITLE | ACC_DESCR => self.acc_value(),
            ACC_ML => self.acc_descr_multiline(c),
            DIR => self.dir(c),
            TEXT => self.text_state(c),
            ELLIPSE => self.ellipse_text(c),
            TRAP => self.trap_text(c),
            EDGE | THICK | DOTTED => self.edge_text(c),
            CLICK => self.click(c),
            CBNAME => self.callback_name(c),
            CBARGS => self.callback_args(c),
            SDATA => self.shape_data(c),
            SDSTR => self.shape_data_str(c),
            _ => false,
        }
    }

    fn initial(&mut self, c: u8) -> bool {
        if self.embed_brace != NONE && self.p >= self.embed_brace {
            if self.p == self.embed_brace {
                return self.embed_body();
            }
            self.embed_brace = NONE;
        }
        let class = CLASS[c as usize];
        if c == b'm' && self.embed_opener() {
            return true;
        }
        if class & KEYWORD_START != 0 && self.keyword(c) {
            return true;
        }
        if (self.dir_next != NONE && self.direction()) || (self.at_next != NONE && self.link_id(c)) {
            return true;
        }
        if class & PUNCT_START != 0 && self.punctuation(c) {
            return true;
        }
        (class & BLANKISH != 0 && self.blank_rule(c)) || self.word(c)
    }

    fn keyword(&mut self, c: u8) -> bool {
        match c {
            b'a' => self.acc_keyword(),
            b'@' => {
                if self.at(self.p + 1) != b'{' {
                    return false;
                }
                self.push_state(SDATA);
                self.token(K::ShapeData, 2)
            }
            b'c' => self.c_keyword(),
            b'"' => {
                self.quote();
                true
            }
            b'h' => {
                let p = self.p;
                if !self.s[p..].starts_with("href") {
                    return false;
                }
                let l = self.sp(p + 4);
                if l == 0 {
                    return false;
                }
                self.emit(K::Href, p, p + 4 + l);
                true
            }
            b'_' => {
                for target in ["_self", "_blank", "_parent", "_top"] {
                    if self.kw(target) {
                        return self.token(K::LinkTarget, target.len());
                    }
                }
                false
            }
            _ => self.own_keyword(c),
        }
    }

    fn bare_swimlane(&self) -> bool {
        let after = self.s[self.p..].strip_prefix("swimlane");
        self.first_graph && after.is_some_and(|r| r.chars().next().is_none_or(|c| c.is_whitespace() || matches!(c, ';' | '<' | '>' | '^')))
    }

    fn own_keyword(&mut self, c: u8) -> bool {
        if c == b's' && self.bare_swimlane() {
            self.first_graph = false;
            self.push_state(DIR);
            return self.token(K::Graph, "swimlane".len());
        }
        let words: &[(&str, K, u8)] = match c {
            b's' => &[("style", K::Style, 0), ("swimlane-beta", K::Graph, 1), ("subgraph", K::Subgraph, 0)],
            b'd' => &[("default", K::Default, 0)],
            b'l' => &[("linkStyle", K::LinkStyle, 0)],
            b'i' => &[("interpolate", K::Interpolate, 0)],
            b'f' => &[("flowchart-elk", K::Graph, 1), ("flowchart", K::Graph, 1)],
            b'g' => &[("graph", K::Graph, 1)],
            b'e' => &[("end", K::End, 2)],
            _ => return false,
        };
        for &(word, kind, tail) in words {
            if !self.kw(word) {
                continue;
            }
            if tail == 1 {
                if self.first_graph {
                    self.first_graph = false;
                    self.push_state(DIR);
                }
                return self.token(kind, word.len());
            }
            let mut e = self.p + word.len();
            if tail == 2 {
                e = self.skip_ws(e);
            }
            self.emit(kind, self.p, e);
            return true;
        }
        false
    }

    /// `accTitle\s*:\s*` and the like: the end of the match, or None
    fn acc_match(&mut self, word: &str, colon: bool) -> Option<usize> {
        let p = self.p;
        if !self.s[p..].starts_with(word) {
            return None;
        }
        let mut i = self.skip_ws(p + word.len());
        if colon {
            if self.at(i) != b':' {
                return None;
            }
            i = self.skip_ws(i + 1);
        } else {
            if self.at(i) != b'{' {
                return None;
            }
            i = self.skip_ws(i + 1);
        }
        Some(i)
    }

    fn acc_keyword(&mut self) -> bool {
        if !self.s[self.p..].starts_with("acc") {
            return false;
        }
        if let Some(e) = self.acc_match("accTitle", true) {
            self.push_state(ACC_TITLE);
            self.emit(K::AccTitle, self.p, e);
            return true;
        }
        if let Some(e) = self.acc_match("accDescr", true) {
            self.push_state(ACC_DESCR);
            self.emit(K::AccDescr, self.p, e);
            return true;
        }
        if let Some(e) = self.acc_match("accDescr", false) {
            self.push_state(ACC_ML);
            self.p = e;
            return true;
        }
        false
    }

    fn c_keyword(&mut self) -> bool {
        let p = self.p;
        // `call\s+`
        if self.s[p..].starts_with("call") {
            let e = self.skip_ws(p + 4);
            if e > p + 4 {
                self.push_state(CBNAME);
                self.p = e;
                return true;
            }
        }
        if self.kw("classDef") {
            return self.token(K::ClassDef, 8);
        }
        if self.kw("class") {
            return self.token(K::Class, 5);
        }
        if self.s[p..].starts_with("click") {
            let e = self.skip_ws(p + 5);
            if e > p + 5 {
                self.push_state(CLICK);
                // the keyword alone; the parser reads past it
                self.p = e;
                return true;
            }
        }
        false
    }

    /// `.*direction\s+XX[^\n]*` on a line that holds `direction`
    fn direction(&mut self) -> bool {
        let p = self.p;
        if self.dir_next == NONE || p < self.dir_failed {
            return false;
        }
        if self.dir_next < p {
            self.dir_next = self.s[p..].find("direction").map_or(NONE, |x| p + x);
        }
        if self.dir_next == NONE {
            return false;
        }
        if self.line_end_at == NONE || self.line_end_at < p {
            // where `.*direction` stops: a line terminator
            self.line_end_at = self.s[p..].find(['\n', '\r', '\u{2028}', '\u{2029}']).map_or(self.n, |x| p + x);
        }
        if self.dir_next >= self.line_end_at {
            return false;
        }
        for (i, word) in ["TB", "BT", "RL", "LR", "TD"].iter().enumerate() {
            if let Some(e) = self.m_direction(p, word) {
                let k = [K::DirectionTB, K::DirectionBT, K::DirectionRL, K::DirectionLR, K::DirectionTD][i];
                self.emit(k, p, e);
                return true;
            }
        }
        self.dir_failed = self.line_end_at;
        false
    }

    /// `.*direction\s+<word>[^\n\r]*` at `p`: the last `direction` of the line that is followed
    /// by blanks and the word
    fn m_direction(&self, p: usize, word: &str) -> Option<usize> {
        let le = self.line_end_at;
        let mut q = self.s[p..le].rfind("direction").map(|x| p + x);
        while let Some(at) = q {
            let mut j = at + 9;
            let ws = j;
            loop {
                let l = self.sp(j);
                if l == 0 {
                    break;
                }
                j += l;
            }
            if j > ws && self.s[j..].starts_with(word) {
                let mut e = j + 2;
                while e < self.n && !is_nl(self.t[e]) {
                    e += 1;
                }
                return Some(e);
            }
            q = if at > p { self.s[p..at + 8].rfind("direction").map(|x| p + x) } else { None };
        }
        None
    }

    fn is_run_break(&self, ch: u8, q: usize) -> bool {
        is_link_id_stop(ch) || ch == b'"' || self.sp(q) > 0
    }

    /// a link id: a run of id characters up to its last `@` not followed by `{` or `"`
    fn link_id(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.at_next == NONE || self.is_run_break(c, p) {
            return false;
        }
        if p >= self.run_end {
            self.scan_run(p);
        }
        if self.run_at == NONE || self.run_at <= p {
            return false;
        }
        self.emit(K::LinkId, p, self.run_at + 1);
        true
    }

    fn scan_run(&mut self, p: usize) {
        if self.at_next != NONE && self.at_next < p {
            self.at_next = self.s[p..].find('@').map_or(NONE, |x| p + x);
        }
        let mut q = p;
        while q < self.n && !self.is_run_break(self.t[q], q) {
            q += 1;
        }
        self.run_end = q;
        self.run_at = NONE;
        if self.at_next != NONE && self.at_next < q {
            // the last `@` of the run that `{` or `"` does not follow
            let mut k = q.min(self.n - 1);
            while k > self.at_next {
                k -= 1;
                if self.t[k] == b'@' {
                    let after = self.at(k + 1);
                    if after != b'{' && after != b'"' {
                        self.run_at = k;
                        return;
                    }
                }
            }
        }
    }

    fn punctuation(&mut self, c: u8) -> bool {
        let p = self.p;
        if c.is_ascii_digit() {
            let mut e = p + 1;
            while self.at(e).is_ascii_digit() {
                e += 1;
            }
            self.emit(K::Num, p, e);
            return true;
        }
        match c {
            b'#' => {
                if self.entity_at(p) {
                    return false;
                }
                self.token(K::Brkt, 1)
            }
            b':' => {
                if self.at(p + 1) == b':' && self.at(p + 2) == b':' {
                    self.token(K::StyleSeparator, 3)
                } else {
                    self.token(K::Colon, 1)
                }
            }
            b'&' => self.token(K::Amp, 1),
            b';' => self.token(K::Semi, 1),
            b',' => self.token(K::Comma, 1),
            b'*' => self.token(K::Mult, 1),
            b'^' => self.token(K::Up, 1),
            _ => self.shape_or_link(c),
        }
    }

    fn shape_or_link(&mut self, c: u8) -> bool {
        match c {
            b'x' | b'o' | b'.' => self.link(c) || self.node_string(),
            b'<' => self.link(c) || self.token(K::TagStart, 1),
            b'-' => self.link(c) || self.node_string() || self.token(K::Minus, 1),
            b'=' | b'~' => self.link(c),
            _ => self.shape(c),
        }
    }

    fn shape(&mut self, c: u8) -> bool {
        let p = self.p;
        match c {
            b'[' => {
                if self.at(p + 1) == b'|' {
                    return self.token(K::VertexWithPropsStart, 2);
                }
                self.opener(c)
            }
            b'(' | b'|' | b'{' => self.opener(c),
            b'>' => {
                self.push_state(TEXT);
                self.token(K::TagEnd, 1)
            }
            b'\\' => {
                if self.at(p + 1) == b'|' {
                    return self.token(K::Sep, 2);
                }
                self.node_string()
            }
            b'v' => {
                if !is_word(self.at(p + 1)) {
                    return self.token(K::Down, 1);
                }
                self.node_string()
            }
            _ => false,
        }
    }

    fn opener(&mut self, c: u8) -> bool {
        let p = self.p;
        match c {
            b'(' => {
                let d = self.at(p + 1);
                if d == b'-' {
                    self.open(ELLIPSE, K::EllipseStart, 2)
                } else if d == b'[' {
                    self.open(TEXT, K::StadiumStart, 2)
                } else if d == b'(' && self.at(p + 2) == b'(' {
                    self.open(TEXT, K::DoubleCircleStart, 3)
                } else {
                    self.open(TEXT, K::PS, 1)
                }
            }
            b'[' => {
                let d = self.at(p + 1);
                if d == b'[' {
                    self.open(TEXT, K::SubroutineStart, 2)
                } else if d == b'(' {
                    self.open(TEXT, K::CylinderStart, 2)
                } else if d == b'/' {
                    self.open(TRAP, K::TrapStart, 2)
                } else if d == b'\\' {
                    self.open(TRAP, K::InvTrapStart, 2)
                } else {
                    self.open(TEXT, K::SQS, 1)
                }
            }
            b'|' => self.open(TEXT, K::Pipe, 1),
            b'{' => self.open(TEXT, K::DiamondStart, 1),
            _ => false,
        }
    }

    fn node_string(&mut self) -> bool {
        let p = self.p;
        let mut q = p;
        let t = self.t;
        let n = self.n;
        while q < n {
            let ch = t[q];
            if ch == b'#' && self.entity_at(q) {
                break;
            }
            if is_node(ch) {
                q += 1;
            } else if ch == b'-' && q + 1 < n {
                let d = t[q + 1];
                if d == b'>' || d == b'-' || d == b'.' {
                    break;
                }
                q += 1;
            } else {
                break;
            }
        }
        if q == p {
            return false;
        }
        self.emit(K::NodeString, p, q);
        true
    }

    fn word(&mut self, c: u8) -> bool {
        if c < 0x80 {
            return self.node_string();
        }
        let Some(ch) = self.s[self.p..].chars().next() else { return false };
        if !is_unicode_letter(ch) {
            return false;
        }
        self.token(K::UnicodeText, ch.len_utf8())
    }

    /// the INITIAL link rules at p; `c` is a blank or a character a link may start with
    fn link(&mut self, c: u8) -> bool {
        let p = self.p;
        let d = self.link_char(p);
        if d == b'-' {
            if let Some(e) = self.m_link(p, b'-') {
                self.emit(K::Link, p, e);
                return true;
            }
            if let Some(e) = self.m_start(p, b'-') {
                self.push_state(EDGE);
                self.emit(K::StartLink, p, e);
                return true;
            }
            if let Some(e) = self.m_dotted(p) {
                self.emit(K::Link, p, e);
                return true;
            }
            if let Some(e) = self.m_dotted_start(p) {
                self.push_state(DOTTED);
                self.emit(K::StartLink, p, e);
                return true;
            }
        } else if d == b'=' {
            if let Some(e) = self.m_link(p, b'=') {
                self.emit(K::Link, p, e);
                return true;
            }
            if let Some(e) = self.m_start(p, b'=') {
                self.push_state(THICK);
                self.emit(K::StartLink, p, e);
                return true;
            }
        } else if d == b'.' {
            if let Some(e) = self.m_dotted(p) {
                self.emit(K::Link, p, e);
                return true;
            }
        }
        c != b'-' && c != b'=' && c != b'.' && self.invis_link()
    }

    /// blanks: a link that opens with them, line breaks, or a space token
    fn blank_rule(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.sp(p) == 0 {
            return false;
        }
        if self.link(c) {
            return true;
        }
        let mut e = p;
        while self.at(e) == b'\n' {
            e += 1;
        }
        if e > p {
            self.emit(K::Newline, p, e);
            return true;
        }
        // `[^\S\n\r]+`
        let mut e = p;
        loop {
            let l = self.sp(e);
            if l == 0 || is_nl(self.t[e]) {
                break;
            }
            e += l;
        }
        if e > p {
            self.emit(K::Space, p, e);
            return true;
        }
        false
    }

    fn quote(&mut self) {
        if self.at(self.p + 1) == b'`' {
            self.push_state(MD_STRING);
            self.p += 2;
        } else {
            self.push_state(STRING);
            self.p += 1;
        }
    }

    fn next_quote(&self, from: usize) -> usize {
        self.find(b'"', from)
    }

    fn string(&mut self, c: u8) -> bool {
        if c == b'"' {
            if self.at(self.p + 1) == b'`' {
                self.push_state(MD_STRING);
                self.p += 2;
            } else {
                self.pop_state();
                self.p += 1;
            }
        } else {
            let e = self.next_quote(self.p);
            self.emit(K::Str, self.p, e);
        }
        true
    }

    fn md_string(&mut self, c: u8) -> bool {
        if c == b'`' {
            if self.at(self.p + 1) != b'"' {
                return false;
            }
            self.pop_state();
            self.p += 2;
            return true;
        }
        if c == b'"' {
            self.quote();
            return true;
        }
        let mut q = self.p + self.clen(self.p);
        while q < self.n {
            let ch = self.t[q];
            if ch == b'`' || ch == b'"' {
                break;
            }
            q += 1;
        }
        self.emit(K::MdStr, self.p, q);
        true
    }

    fn acc_value(&mut self) -> bool {
        let k = if self.state == ACC_TITLE { K::AccTitleValue } else { K::AccDescrValue };
        let mut e = self.p;
        while e < self.n && !is_nl(self.t[e]) {
            e += 1;
        }
        self.pop_state();
        self.emit(k, self.p, e);
        true
    }

    fn acc_descr_multiline(&mut self, c: u8) -> bool {
        if c == b'}' {
            self.pop_state();
            self.p += 1;
        } else {
            let e = self.find(b'}', self.p);
            self.emit(K::AccDescrMultilineValue, self.p, e);
        }
        true
    }

    fn dir(&mut self, c: u8) -> bool {
        let p = self.p;
        if c == b'"' {
            self.quote();
            return true;
        }
        // `(\r?\n)*\s*\n`: a blank run up to its last line feed
        let mut j = p;
        let mut last = NONE;
        loop {
            let l = self.sp(j);
            if l == 0 {
                break;
            }
            if self.t[j] == b'\n' {
                last = j;
            }
            j += l;
        }
        if last != NONE {
            self.pop_state();
            self.emit(K::NoDir, p, last + 1);
            return true;
        }
        let i = self.skip_ws(p);
        let d = self.at(i);
        let two = |a: u8, b: u8| d == a && self.at(i + 1) == b;
        let e = if (two(b'L', b'R') || two(b'R', b'L') || two(b'T', b'B') || two(b'B', b'T') || two(b'T', b'D') || two(b'B', b'R')) && !is_word(self.at(i + 2)) {
            Some(i + 2)
        } else if matches!(d, b'<' | b'>' | b'^') {
            Some(i + 1)
        } else if d == b'v' && !is_word(self.at(i + 1)) {
            Some(i + 1)
        } else {
            None
        };
        if let Some(e) = e {
            self.pop_state();
            self.emit(K::Dir, p, e);
            return true;
        }
        if let Some(r) = self.label_token(c) {
            return r;
        }
        self.opener(c)
    }

    /// an invisible link (`~~~`) inside a label or after the header keyword
    fn label_token(&mut self, c: u8) -> Option<bool> {
        if (c == b'~' || self.sp(self.p) > 0) && self.invis_link() { Some(true) } else { None }
    }

    /// the end of the label run that starts before `q`: the first stop character (or a quote)
    fn run_end_at(&self, mut q: usize, stop: fn(u8) -> bool, quotes: bool) -> usize {
        let t = self.t;
        while q < self.n {
            let ch = t[q];
            if stop(ch) || (quotes && ch == b'"') {
                break;
            }
            q += 1;
        }
        q
    }

    fn text_state(&mut self, c: u8) -> bool {
        let p = self.p;
        let d = self.at(p + 1);
        match c {
            b'(' | b'[' | b'{' => return self.opener(c),
            b']' => {
                self.pop_state();
                return if d == b')' {
                    self.token(K::StadiumEnd, 2)
                } else if d == b']' {
                    self.token(K::SubroutineEnd, 2)
                } else {
                    self.token(K::SQE, 1)
                };
            }
            b')' => {
                self.pop_state();
                return if d == b']' {
                    self.token(K::CylinderEnd, 2)
                } else if d == b')' && self.at(p + 2) == b')' {
                    self.token(K::DoubleCircleEnd, 3)
                } else {
                    self.token(K::PE, 1)
                };
            }
            b'|' => {
                self.pop_state();
                return self.token(K::Pipe, 1);
            }
            b'}' => {
                self.pop_state();
                return self.token(K::DiamondStop, 1);
            }
            b'"' => {
                self.quote();
                return true;
            }
            _ => {}
        }
        if let Some(r) = self.label_token(c) {
            return r;
        }
        let e = self.run_end_at(p + self.clen(p), is_text_stop, true);
        self.emit(K::Text, p, e);
        true
    }

    fn ellipse_run(&mut self, mut q: usize) -> usize {
        while q < self.n {
            let ch = self.t[q];
            if is_ellipse_stop(ch) || ch == b'"' {
                break;
            }
            if (ch == b'-' || ch == b'/') && self.at(q + 1) == b')' {
                break;
            }
            let sp = self.sp(q);
            if (ch == b'~' || sp > 0) && self.invis_ahead(q) && self.m_invis(q).is_some() {
                break;
            }
            // `\s*~~~` fails alike from every blank of the run
            if sp > 0 {
                q = self.blank_run_end(q);
            }
            q += self.clen(q);
        }
        q
    }

    fn ellipse_text(&mut self, c: u8) -> bool {
        let p = self.p;
        let d = self.at(p + 1);
        if c == b'"' {
            self.quote();
            return true;
        }
        if let Some(r) = self.label_token(c) {
            return r;
        }
        if (c == b'-' || c == b'/' || c == b')') && d == b')' {
            self.pop_state();
            return self.token(K::EllipseEnd, 2);
        }
        if c == b'(' || c == b'[' || c == b'{' {
            return self.opener(c);
        }
        if c == b')' || c == b']' || c == b'}' {
            return false;
        }
        let e = self.ellipse_run(p + self.clen(p));
        self.emit(K::Text, p, e);
        true
    }

    fn trap_text(&mut self, c: u8) -> bool {
        let p = self.p;
        let d = self.at(p + 1);
        if c == b'"' {
            self.quote();
            return true;
        }
        if let Some(r) = self.label_token(c) {
            return r;
        }
        let end = d == b']';
        match c {
            b'(' => {
                if !end {
                    return self.opener(c);
                }
                self.pop_state();
                return self.token(K::TrapEnd, 2);
            }
            b'[' | b'{' => return self.opener(c),
            b'\\' => {
                if !end {
                    return self.token(K::Text, 1);
                }
                self.pop_state();
                return self.token(K::TrapEnd, 2);
            }
            b'/' => {
                if !end {
                    return self.token(K::Text, 1);
                }
                self.pop_state();
                return self.token(K::InvTrapEnd, 2);
            }
            b']' | b')' => {
                if !end {
                    return false;
                }
                self.pop_state();
                return self.token(K::TrapEnd, 2);
            }
            b'}' => return false,
            _ => {}
        }
        if (c == b'?' || c == b'=') && end {
            self.pop_state();
            return self.token(K::TrapEnd, 2);
        }
        let e = self.run_end_at(p + self.clen(p), is_trap_stop, false);
        self.emit(K::Text, p, e);
        true
    }

    fn edge_text(&mut self, c: u8) -> bool {
        match self.state {
            THICK => self.edge_text_of(c, b'=', 0),
            DOTTED => self.edge_text_of(c, b'.', b'-'),
            _ => self.edge_text_of(c, b'-', 0),
        }
    }

    fn edge_re(&mut self, q: usize, a: u8) -> Option<usize> {
        match a {
            b'=' => self.m_link(q, b'='),
            b'.' => self.m_dotted(q),
            _ => self.m_link(q, b'-'),
        }
    }

    /// edge text of a link opened with `a` (`-`, `=` or `.`); `b` also closes a dotted one
    fn edge_text_of(&mut self, c: u8, a: u8, b: u8) -> bool {
        let p = self.p;
        if c == b'"' {
            self.quote();
            return true;
        }
        let d = self.link_char(p);
        if d == a || (b != 0 && d == b) {
            if let Some(e) = self.edge_re(p, a) {
                self.pop_state();
                self.emit(K::Link, p, e);
                return true;
            }
        }
        if c == a && (a != b'-' || self.at(p + 1) == b'-') {
            return false;
        }
        let mut q = p + self.clen(p);
        while q < self.n {
            let ch = self.t[q];
            if ch == b'"' {
                break;
            }
            if ch == a {
                if a != b'-' || self.at(q + 1) == b'-' {
                    break;
                }
            } else if matches!(ch, b'x' | b'o' | b'<') || (b != 0 && ch == b) || self.sp(q) > 0 {
                let dd = self.link_char(q);
                if (dd == a || (b != 0 && dd == b)) && self.edge_re(q, a).is_some() {
                    break;
                }
                // the link pattern opens with `\s*`: from any later blank of this run it reaches
                // the same character and fails the same way, so the run is skipped
                if self.sp(q) > 0 {
                    q = self.blank_run_end(q);
                }
            }
            q += self.clen(q);
        }
        self.emit(K::EdgeText, p, q);
        true
    }

    fn click(&mut self, c: u8) -> bool {
        if c == b'"' {
            self.quote();
        } else if self.sp(self.p) > 0 {
            self.pop_state();
            self.p += self.sp(self.p);
        } else {
            let mut q = self.p + self.clen(self.p);
            while q < self.n && self.sp(q) == 0 {
                q += 1;
            }
            self.emit(K::Click, self.p, q);
        }
        true
    }

    fn callback_name(&mut self, c: u8) -> bool {
        if c == b'(' {
            // `\(\s*\)`
            let i = self.skip_ws(self.p + 1);
            let e = if self.at(i) == b')' { Some(i + 1) } else { None };
            self.pop_state();
            match e {
                Some(e) => self.p = e,
                None => {
                    self.push_state(CBARGS);
                    self.p += 1;
                }
            }
        } else {
            let e = self.find(b'(', self.p);
            self.emit(K::CallbackName, self.p, e);
        }
        true
    }

    fn callback_args(&mut self, c: u8) -> bool {
        if c == b')' {
            self.pop_state();
            self.p += 1;
        } else {
            let e = self.find(b')', self.p);
            self.emit(K::CallbackArgs, self.p, e);
        }
        true
    }

    fn shape_data(&mut self, c: u8) -> bool {
        let p = self.p;
        if c == b'"' {
            self.push_state(SDSTR);
            return self.token(K::ShapeData, 1);
        }
        if c == b'}' {
            self.pop_state();
            return self.token(K::ShapeDataEnd, 1);
        }
        if c == b'^' {
            return false;
        }
        let t = self.t;
        let mut q = p + self.clen(p);
        while q < self.n && !(t[q] == b'}' || t[q] == b'^' || t[q] == b'"') {
            q += 1;
        }
        self.emit(K::ShapeData, p, q);
        true
    }

    fn shape_data_str(&mut self, c: u8) -> bool {
        if c == b'"' {
            self.pop_state();
            return self.token(K::ShapeData, 1);
        }
        let e = self.next_quote(self.p);
        self.emit(K::ShapeData, self.p, e);
        true
    }

    /// `mermaid` opening a block: first on its line (or after `;`), then a blank, and the line
    /// ends in `{`
    fn embed_opener(&mut self) -> bool {
        let p = self.p;
        if !self.s[p..].starts_with("mermaid") {
            return false;
        }
        let mut b = p as isize - 1;
        while b >= 0 && is_blank(self.t[b as usize]) {
            b -= 1;
        }
        if b >= 0 && !is_nl(self.t[b as usize]) && self.t[b as usize] != b';' {
            return false;
        }
        let mut e = p;
        while e < self.n && !is_nl(self.t[e]) {
            e += 1;
        }
        let Some(brace) = self.opener_brace(p, e) else { return false };
        self.embed_brace = brace;
        self.token(K::Embed, 7)
    }

    fn opener_brace(&self, p: usize, end: usize) -> Option<usize> {
        if !self.s[p..].starts_with("mermaid") || !is_blank(self.at(p + 7)) {
            return None;
        }
        let mut last = end - 1;
        while last > p + 7 && is_blank(self.t[last]) {
            last -= 1;
        }
        if self.t[last] != b'{' {
            return None;
        }
        let mut id = p + 7;
        while id < last && is_blank(self.t[id]) {
            id += 1;
        }
        if id == last { None } else { Some(last) }
    }

    fn ends_in_brace(&self, a: usize, e: usize) -> bool {
        let mut quoted = false;
        let mut last = 0u8;
        let mut last_quoted = false;
        for j in a..e {
            let c = self.t[j];
            if c == b'"' {
                quoted = !quoted;
            }
            if !is_blank(c) {
                last = c;
                last_quoted = quoted;
            }
        }
        last == b'{' && !last_quoted
    }

    fn closing_line(&self, s: usize, end: usize) -> Option<usize> {
        let mut depth = 1;
        let mut line = s;
        while line < end {
            let mut e = line;
            while e < end && self.t[e] != b'\n' && self.t[e] != b'\r' {
                e += 1;
            }
            let mut a = line;
            while a < e && is_blank(self.t[a]) {
                a += 1;
            }
            if self.at(a) == b'}' {
                depth -= 1;
                if depth == 0 {
                    return Some(line);
                }
            }
            if self.ends_in_brace(a, e) {
                depth += 1;
            }
            line = e + if self.at(e) == b'\r' && self.at(e + 1) == b'\n' { 2 } else { 1 };
        }
        None
    }

    /// the opener's `{`, then the body as one token, then the `}` that closes it
    fn embed_body(&mut self) -> bool {
        let p = self.p;
        self.embed_brace = NONE;
        self.emit(K::EmbedOpen, p, p + 1);
        let mut s = p + 1;
        while s < self.len && !is_nl(self.t[s]) {
            s += 1;
        }
        if self.at(s) == b'\r' && self.at(s + 1) == b'\n' {
            s += 1;
        }
        s = (s + 1).min(self.len);
        match self.closing_line(s, self.len) {
            None => self.emit(K::EmbedBody, s, self.len),
            Some(line) => {
                self.emit(K::EmbedBody, s, line);
                let mut a = line;
                while a < self.len && is_blank(self.t[a]) {
                    a += 1;
                }
                self.emit(K::EmbedEnd, a, a + 1);
            }
        }
        true
    }
}

const LETTERS: &[(u32, u32)] = &[
    (0x00AA, 0x00AA),
    (0x00B5, 0x00B5),
    (0x00BA, 0x00BA),
    (0x00C0, 0x00D6),
    (0x00D8, 0x00F6),
    (0x00F8, 0x02C1),
    (0x02C6, 0x02D1),
    (0x02E0, 0x02E4),
    (0x02EC, 0x02EC),
    (0x02EE, 0x02EE),
    (0x0370, 0x0374),
    (0x0376, 0x0377),
    (0x037A, 0x037D),
    (0x0386, 0x0386),
    (0x0388, 0x038A),
    (0x038C, 0x038C),
    (0x038E, 0x03A1),
    (0x03A3, 0x03F5),
    (0x03F7, 0x0481),
    (0x048A, 0x0527),
    (0x0531, 0x0556),
    (0x0559, 0x0559),
    (0x0561, 0x0587),
    (0x05D0, 0x05EA),
    (0x05F0, 0x05F2),
    (0x0620, 0x064A),
    (0x066E, 0x066F),
    (0x0671, 0x06D3),
    (0x06D5, 0x06D5),
    (0x06E5, 0x06E6),
    (0x06EE, 0x06EF),
    (0x06FA, 0x06FC),
    (0x06FF, 0x06FF),
    (0x0710, 0x0710),
    (0x0712, 0x072F),
    (0x074D, 0x07A5),
    (0x07B1, 0x07B1),
    (0x07CA, 0x07EA),
    (0x07F4, 0x07F5),
    (0x07FA, 0x07FA),
    (0x0800, 0x0815),
    (0x081A, 0x081A),
    (0x0824, 0x0824),
    (0x0828, 0x0828),
    (0x0840, 0x0858),
    (0x08A0, 0x08A0),
    (0x08A2, 0x08AC),
    (0x0904, 0x0939),
    (0x093D, 0x093D),
    (0x0950, 0x0950),
    (0x0958, 0x0961),
    (0x0971, 0x0977),
    (0x0979, 0x097F),
    (0x0985, 0x098C),
    (0x098F, 0x0990),
    (0x0993, 0x09A8),
    (0x09AA, 0x09B0),
    (0x09B2, 0x09B2),
    (0x09B6, 0x09B9),
    (0x09BD, 0x09BD),
    (0x09CE, 0x09CE),
    (0x09DC, 0x09DD),
    (0x09DF, 0x09E1),
    (0x09F0, 0x09F1),
    (0x0A05, 0x0A0A),
    (0x0A0F, 0x0A10),
    (0x0A13, 0x0A28),
    (0x0A2A, 0x0A30),
    (0x0A32, 0x0A33),
    (0x0A35, 0x0A36),
    (0x0A38, 0x0A39),
    (0x0A59, 0x0A5C),
    (0x0A5E, 0x0A5E),
    (0x0A72, 0x0A74),
    (0x0A85, 0x0A8D),
    (0x0A8F, 0x0A91),
    (0x0A93, 0x0AA8),
    (0x0AAA, 0x0AB0),
    (0x0AB2, 0x0AB3),
    (0x0AB5, 0x0AB9),
    (0x0ABD, 0x0ABD),
    (0x0AD0, 0x0AD0),
    (0x0AE0, 0x0AE1),
    (0x0B05, 0x0B0C),
    (0x0B0F, 0x0B10),
    (0x0B13, 0x0B28),
    (0x0B2A, 0x0B30),
    (0x0B32, 0x0B33),
    (0x0B35, 0x0B39),
    (0x0B3D, 0x0B3D),
    (0x0B5C, 0x0B5D),
    (0x0B5F, 0x0B61),
    (0x0B71, 0x0B71),
    (0x0B83, 0x0B83),
    (0x0B85, 0x0B8A),
    (0x0B8E, 0x0B90),
    (0x0B92, 0x0B95),
    (0x0B99, 0x0B9A),
    (0x0B9C, 0x0B9C),
    (0x0B9E, 0x0B9F),
    (0x0BA3, 0x0BA4),
    (0x0BA8, 0x0BAA),
    (0x0BAE, 0x0BB9),
    (0x0BD0, 0x0BD0),
    (0x0C05, 0x0C0C),
    (0x0C0E, 0x0C10),
    (0x0C12, 0x0C28),
    (0x0C2A, 0x0C33),
    (0x0C35, 0x0C39),
    (0x0C3D, 0x0C3D),
    (0x0C58, 0x0C59),
    (0x0C60, 0x0C61),
    (0x0C85, 0x0C8C),
    (0x0C8E, 0x0C90),
    (0x0C92, 0x0CA8),
    (0x0CAA, 0x0CB3),
    (0x0CB5, 0x0CB9),
    (0x0CBD, 0x0CBD),
    (0x0CDE, 0x0CDE),
    (0x0CE0, 0x0CE1),
    (0x0CF1, 0x0CF2),
    (0x0D05, 0x0D0C),
    (0x0D0E, 0x0D10),
    (0x0D12, 0x0D3A),
    (0x0D3D, 0x0D3D),
    (0x0D4E, 0x0D4E),
    (0x0D60, 0x0D61),
    (0x0D7A, 0x0D7F),
    (0x0D85, 0x0D96),
    (0x0D9A, 0x0DB1),
    (0x0DB3, 0x0DBB),
    (0x0DBD, 0x0DBD),
    (0x0DC0, 0x0DC6),
    (0x0E01, 0x0E30),
    (0x0E32, 0x0E33),
    (0x0E40, 0x0E46),
    (0x0E81, 0x0E82),
    (0x0E84, 0x0E84),
    (0x0E87, 0x0E88),
    (0x0E8A, 0x0E8A),
    (0x0E8D, 0x0E8D),
    (0x0E94, 0x0E97),
    (0x0E99, 0x0E9F),
    (0x0EA1, 0x0EA3),
    (0x0EA5, 0x0EA5),
    (0x0EA7, 0x0EA7),
    (0x0EAA, 0x0EAB),
    (0x0EAD, 0x0EB0),
    (0x0EB2, 0x0EB3),
    (0x0EBD, 0x0EBD),
    (0x0EC0, 0x0EC4),
    (0x0EC6, 0x0EC6),
    (0x0EDC, 0x0EDF),
    (0x0F00, 0x0F00),
    (0x0F40, 0x0F47),
    (0x0F49, 0x0F6C),
    (0x0F88, 0x0F8C),
    (0x1000, 0x102A),
    (0x103F, 0x103F),
    (0x1050, 0x1055),
    (0x105A, 0x105D),
    (0x1061, 0x1061),
    (0x1065, 0x1066),
    (0x106E, 0x1070),
    (0x1075, 0x1081),
    (0x108E, 0x108E),
    (0x10A0, 0x10C5),
    (0x10C7, 0x10C7),
    (0x10CD, 0x10CD),
    (0x10D0, 0x10FA),
    (0x10FC, 0x1248),
    (0x124A, 0x124D),
    (0x1250, 0x1256),
    (0x1258, 0x1258),
    (0x125A, 0x125D),
    (0x1260, 0x1288),
    (0x128A, 0x128D),
    (0x1290, 0x12B0),
    (0x12B2, 0x12B5),
    (0x12B8, 0x12BE),
    (0x12C0, 0x12C0),
    (0x12C2, 0x12C5),
    (0x12C8, 0x12D6),
    (0x12D8, 0x1310),
    (0x1312, 0x1315),
    (0x1318, 0x135A),
    (0x1380, 0x138F),
    (0x13A0, 0x13F4),
    (0x1401, 0x166C),
    (0x166F, 0x167F),
    (0x1681, 0x169A),
    (0x16A0, 0x16EA),
    (0x1700, 0x170C),
    (0x170E, 0x1711),
    (0x1720, 0x1731),
    (0x1740, 0x1751),
    (0x1760, 0x176C),
    (0x176E, 0x1770),
    (0x1780, 0x17B3),
    (0x17D7, 0x17D7),
    (0x17DC, 0x17DC),
    (0x1820, 0x1877),
    (0x1880, 0x18A8),
    (0x18AA, 0x18AA),
    (0x18B0, 0x18F5),
    (0x1900, 0x191C),
    (0x1950, 0x196D),
    (0x1970, 0x1974),
    (0x1980, 0x19AB),
    (0x19C1, 0x19C7),
    (0x1A00, 0x1A16),
    (0x1A20, 0x1A54),
    (0x1AA7, 0x1AA7),
    (0x1B05, 0x1B33),
    (0x1B45, 0x1B4B),
    (0x1B83, 0x1BA0),
    (0x1BAE, 0x1BAF),
    (0x1BBA, 0x1BE5),
    (0x1C00, 0x1C23),
    (0x1C4D, 0x1C4F),
    (0x1C5A, 0x1C7D),
    (0x1CE9, 0x1CEC),
    (0x1CEE, 0x1CF1),
    (0x1CF5, 0x1CF6),
    (0x1D00, 0x1DBF),
    (0x1E00, 0x1F15),
    (0x1F18, 0x1F1D),
    (0x1F20, 0x1F45),
    (0x1F48, 0x1F4D),
    (0x1F50, 0x1F57),
    (0x1F59, 0x1F59),
    (0x1F5B, 0x1F5B),
    (0x1F5D, 0x1F5D),
    (0x1F5F, 0x1F7D),
    (0x1F80, 0x1FB4),
    (0x1FB6, 0x1FBC),
    (0x1FBE, 0x1FBE),
    (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FCC),
    (0x1FD0, 0x1FD3),
    (0x1FD6, 0x1FDB),
    (0x1FE0, 0x1FEC),
    (0x1FF2, 0x1FF4),
    (0x1FF6, 0x1FFC),
    (0x2071, 0x2071),
    (0x207F, 0x207F),
    (0x2090, 0x209C),
    (0x2102, 0x2102),
    (0x2107, 0x2107),
    (0x210A, 0x2113),
    (0x2115, 0x2115),
    (0x2119, 0x211D),
    (0x2124, 0x2124),
    (0x2126, 0x2126),
    (0x2128, 0x2128),
    (0x212A, 0x212D),
    (0x212F, 0x2139),
    (0x213C, 0x213F),
    (0x2145, 0x2149),
    (0x214E, 0x214E),
    (0x2183, 0x2184),
    (0x2C00, 0x2C2E),
    (0x2C30, 0x2C5E),
    (0x2C60, 0x2CE4),
    (0x2CEB, 0x2CEE),
    (0x2CF2, 0x2CF3),
    (0x2D00, 0x2D25),
    (0x2D27, 0x2D27),
    (0x2D2D, 0x2D2D),
    (0x2D30, 0x2D67),
    (0x2D6F, 0x2D6F),
    (0x2D80, 0x2D96),
    (0x2DA0, 0x2DA6),
    (0x2DA8, 0x2DAE),
    (0x2DB0, 0x2DB6),
    (0x2DB8, 0x2DBE),
    (0x2DC0, 0x2DC6),
    (0x2DC8, 0x2DCE),
    (0x2DD0, 0x2DD6),
    (0x2DD8, 0x2DDE),
    (0x2E2F, 0x2E2F),
    (0x3005, 0x3006),
    (0x3031, 0x3035),
    (0x303B, 0x303C),
    (0x3041, 0x3096),
    (0x309D, 0x309F),
    (0x30A1, 0x30FA),
    (0x30FC, 0x30FF),
    (0x3105, 0x312D),
    (0x3131, 0x318E),
    (0x31A0, 0x31BA),
    (0x31F0, 0x31FF),
    (0x3400, 0x4DB5),
    (0x4E00, 0x9FCC),
    (0xA000, 0xA48C),
    (0xA4D0, 0xA4FD),
    (0xA500, 0xA60C),
    (0xA610, 0xA61F),
    (0xA62A, 0xA62B),
    (0xA640, 0xA66E),
    (0xA67F, 0xA697),
    (0xA6A0, 0xA6E5),
    (0xA717, 0xA71F),
    (0xA722, 0xA788),
    (0xA78B, 0xA78E),
    (0xA790, 0xA793),
    (0xA7A0, 0xA7AA),
    (0xA7F8, 0xA801),
    (0xA803, 0xA805),
    (0xA807, 0xA80A),
    (0xA80C, 0xA822),
    (0xA840, 0xA873),
    (0xA882, 0xA8B3),
    (0xA8F2, 0xA8F7),
    (0xA8FB, 0xA8FB),
    (0xA90A, 0xA925),
    (0xA930, 0xA946),
    (0xA960, 0xA97C),
    (0xA984, 0xA9B2),
    (0xA9CF, 0xA9CF),
    (0xAA00, 0xAA28),
    (0xAA40, 0xAA42),
    (0xAA44, 0xAA4B),
    (0xAA60, 0xAA76),
    (0xAA7A, 0xAA7A),
    (0xAA80, 0xAAAF),
    (0xAAB1, 0xAAB1),
    (0xAAB5, 0xAAB6),
    (0xAAB9, 0xAABD),
    (0xAAC0, 0xAAC0),
    (0xAAC2, 0xAAC2),
    (0xAADB, 0xAADD),
    (0xAAE0, 0xAAEA),
    (0xAAF2, 0xAAF4),
    (0xAB01, 0xAB06),
    (0xAB09, 0xAB0E),
    (0xAB11, 0xAB16),
    (0xAB20, 0xAB26),
    (0xAB28, 0xAB2E),
    (0xABC0, 0xABE2),
    (0xAC00, 0xD7A3),
    (0xD7B0, 0xD7C6),
    (0xD7CB, 0xD7FB),
    (0xF900, 0xFA6D),
    (0xFA70, 0xFAD9),
    (0xFB00, 0xFB06),
    (0xFB13, 0xFB17),
    (0xFB1D, 0xFB1D),
    (0xFB1F, 0xFB28),
    (0xFB2A, 0xFB36),
    (0xFB38, 0xFB3C),
    (0xFB3E, 0xFB3E),
    (0xFB40, 0xFB41),
    (0xFB43, 0xFB44),
    (0xFB46, 0xFBB1),
    (0xFBD3, 0xFD3D),
    (0xFD50, 0xFD8F),
    (0xFD92, 0xFDC7),
    (0xFDF0, 0xFDFB),
    (0xFE70, 0xFE74),
    (0xFE76, 0xFEFC),
    (0xFF21, 0xFF3A),
    (0xFF41, 0xFF5A),
    (0xFF66, 0xFFBE),
    (0xFFC2, 0xFFC7),
    (0xFFCA, 0xFFCF),
    (0xFFD2, 0xFFD7),
    (0xFFDA, 0xFFDC),
];
