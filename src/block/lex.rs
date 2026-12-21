//! Mermaid's block lexer: the start conditions and rule order of its jison lexer. The first rule
//! that matches wins (no longest match); a rule whose pattern ends in a word character is followed
//! by `\b`; blanks and line breaks only separate tokens. A character no rule takes is an error, and
//! so is a text that ends inside a string, a shape, a block arrow, an edge label or a statement's
//! last line (jison returns no end token there), so the lexer returns None for them.

use crate::shared::yaml::is_js_space;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum T {
    Block,
    IdBlock,
    Columns,
    SpaceBlock,
    Default,
    LinkStyle,
    Interpolate,
    ClassDef,
    DefaultClassDefId,
    ClassDefId,
    ClassDefStyleOpts,
    Class,
    ClassEntityIds,
    StyleClass,
    Style,
    StyleEntityIds,
    StyleDefinitionData,
    End,
    NodeDStart,
    NodeDEnd,
    BlockArrowStart,
    BlockArrowEnd,
    NodeId,
    Str,
    MdStr,
    Dir,
    Link,
    StartLink,
    LinkLabel,
    Size,
    /// `accTitle` and `accDescr`: no statement takes them
    Acc,
    Eof,
}

pub(crate) struct Tok {
    pub kind: T,
    pub a: usize,
    pub b: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum S {
    Initial,
    Str,
    MdStr,
    Node,
    BlockArrow,
    ArrowDir,
    LLabel,
    ClassDef,
    ClassDefId,
    Class,
    ClassStyle,
    StyleStmnt,
    StyleDefinition,
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

struct Lx<'a> {
    text: &'a str,
    b: &'a [u8],
    n: usize,
    out: Vec<Tok>,
    stack: Vec<S>,
    state: S,
    p: usize,
}

impl Lx<'_> {
    fn at(&self, i: usize) -> u8 {
        self.b.get(i).copied().unwrap_or(0)
    }

    /// the byte length of the `\s` character at `i`, or 0
    fn space_len(&self, i: usize) -> usize {
        let c = self.at(i);
        if c < 0x80 {
            return usize::from(c == b' ' || (9..=13).contains(&c));
        }
        match self.text.get(i..).and_then(|r| r.chars().next()) {
            Some(ch) if is_js_space(ch) => ch.len_utf8(),
            _ => 0,
        }
    }

    fn spaces(&self, mut i: usize) -> usize {
        loop {
            let l = if i < self.n { self.space_len(i) } else { 0 };
            if l == 0 {
                return i;
            }
            i += l;
        }
    }

    fn spaces_after(&self, i: usize) -> usize {
        if i < self.n && self.space_len(i) > 0 { self.spaces(i) } else { i }
    }

    fn word(&self, mut i: usize) -> usize {
        while i < self.n && is_word(self.b[i]) {
            i += 1;
        }
        i
    }

    fn digits(&self, mut i: usize) -> usize {
        while i < self.n && self.b[i].is_ascii_digit() {
            i += 1;
        }
        i
    }

    fn exact(&self, w: &str, i: usize) -> bool {
        self.text[i..].starts_with(w)
    }

    fn keyword(&self, w: &str, i: usize) -> bool {
        self.exact(w, i) && !is_word(self.at(i + w.len()))
    }

    fn emit(&mut self, kind: T, a: usize, b: usize) {
        self.out.push(Tok { kind, a, b });
        self.p = b;
    }

    fn begin(&mut self, kind: T, end: usize, state: S) {
        self.emit(kind, self.p, end);
        self.stack.push(self.state);
        self.state = state;
    }

    fn pop(&mut self, kind: T, end: usize) {
        self.emit(kind, self.p, end);
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    fn swap(&mut self, kind: T, end: usize, state: S) {
        self.emit(kind, self.p, end);
        self.state = state;
    }

    fn id_stop(&self, i: usize) -> bool {
        let c = self.at(i);
        if c < 0x80 {
            return matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b'(' | b'[' | b'-' | b')' | b'{' | b'}' | b'<' | b'>' | b':' | b'=');
        }
        self.space_len(i) > 0
    }

    fn is_tip(&self, c: u8, mark: u8) -> bool {
        c == mark || c == b'x' || c == b'o' || c == b'>'
    }

    fn dash_or_equals_end(&self, q: usize, c: u8) -> Option<usize> {
        let mut e = q + 1;
        while self.at(e) == c {
            e += 1;
        }
        if e - q < 2 {
            return None;
        }
        if self.is_tip(self.at(e), c) {
            return Some(e + 1);
        }
        (e - q >= 3).then_some(e)
    }

    fn link_end(&self, q: usize) -> Option<usize> {
        let c = self.at(q);
        if c == b'-' || c == b'=' {
            if let Some(e) = self.dash_or_equals_end(q, c) {
                return Some(e);
            }
            if c == b'=' {
                return None;
            }
        }
        let dots = if c == b'-' { q + 1 } else { q };
        if self.at(dots) != b'.' {
            return None;
        }
        let mut de = dots;
        while self.at(de) == b'.' {
            de += 1;
        }
        if self.at(de) != b'-' {
            return None;
        }
        Some(if self.is_tip(self.at(de + 1), b'>') { de + 2 } else { de + 1 })
    }

    fn start_link(&mut self, q: usize) -> bool {
        let (d, d2) = (self.at(q), self.at(q + 1));
        let ok = (d == b'-' && (d2 == b'-' || d2 == b'.')) || (d == b'=' && d2 == b'=');
        if !ok {
            return false;
        }
        let e = self.spaces_after(q + 2);
        self.begin(T::StartLink, e, S::LLabel);
        true
    }

    fn link(&mut self, labelled: bool) -> bool {
        let p = self.p;
        let s = if labelled { p } else { self.spaces_after(p) };
        let c = self.at(s);
        let q = if c == b'x' || c == b'o' || c == b'<' { s + 1 } else { s };
        if let Some(end) = self.link_end(q) {
            let e = self.spaces_after(end);
            if labelled {
                self.emit(T::Link, p, e);
            } else {
                self.pop(T::Link, e);
            }
            return true;
        }
        labelled && self.start_link(q)
    }

    fn opener(&self, c: u8, d: u8, e: u8) -> usize {
        match c {
            b'-' => if d == b')' { 2 } else { 0 },
            b'(' => {
                if d == b'(' {
                    if e == b'(' { 3 } else { 2 }
                } else if d == b'-' || d == b'[' {
                    2
                } else {
                    1
                }
            }
            b')' | b'{' => if d == c { 2 } else { 1 },
            b'>' => 1,
            b'[' => if matches!(d, b'[' | b'|' | b'(' | b'\\' | b'/') { 2 } else { 1 },
            _ => 0,
        }
    }

    fn closer(&self, c: u8, d: u8, e: u8) -> usize {
        match c {
            b'(' | b')' => {
                if d == c {
                    if e == c { 3 } else { 2 }
                } else if if c == b'(' { d == b'-' } else { d == b']' } {
                    2
                } else {
                    1
                }
            }
            b'}' => if d == b'}' { 2 } else { 1 },
            b'-' => if d == b')' { 2 } else { 0 },
            b']' => if matches!(d, b']' | b')' | b'>') { 2 } else { 1 },
            b'\\' | b'/' => if d == b']' { 2 } else { 0 },
            _ => 0,
        }
    }

    /// a `"` (then a backtick for a markdown string) opens a string; false at any other character
    fn quote(&mut self, c: u8, label_kind: Option<T>) -> bool {
        if c != b'"' {
            return false;
        }
        let p = self.p;
        if self.at(p + 1) == b'`' {
            self.p = p + 2;
            self.stack.push(self.state);
            self.state = S::MdStr;
        } else if let Some(k) = label_kind {
            self.begin(k, p + 1, S::Str);
        } else {
            self.p = p + 1;
            self.stack.push(self.state);
            self.state = S::Str;
        }
        true
    }

    fn keyword_blanks(&self, w: &str) -> Option<usize> {
        let p = self.p;
        if !self.exact(w, p) {
            return None;
        }
        let e = self.spaces(p + w.len());
        (e > p + w.len()).then_some(e)
    }

    fn statements(&mut self, c: u8) -> bool {
        let p = self.p;
        match c {
            b'c' => {
                if let Some(s) = self.keyword_blanks("columns") {
                    if self.keyword("auto", s) {
                        self.emit(T::Columns, p, s + 4);
                        return true;
                    }
                    let e = self.digits(s);
                    if e > s {
                        self.emit(T::Columns, p, e);
                        return true;
                    }
                }
                if let Some(e) = self.keyword_blanks("classDef") {
                    self.begin(T::ClassDef, e, S::ClassDef);
                    return true;
                }
                if let Some(e) = self.keyword_blanks("class") {
                    self.begin(T::Class, e, S::Class);
                    return true;
                }
                false
            }
            b's' => {
                if self.exact("space", p) {
                    if self.exact("space:", p) {
                        let e = self.digits(p + 6);
                        if e > p + 6 {
                            self.emit(T::SpaceBlock, p, e);
                            return true;
                        }
                    }
                    if self.keyword("space", p) {
                        self.emit(T::SpaceBlock, p, p + 5);
                        return true;
                    }
                }
                if let Some(e) = self.keyword_blanks("style") {
                    self.begin(T::Style, e, S::StyleStmnt);
                    return true;
                }
                false
            }
            b'd' => self.kw_token("default", T::Default),
            b'l' => self.kw_token("linkStyle", T::LinkStyle),
            b'i' => self.kw_token("interpolate", T::Interpolate),
            b'a' => {
                let title = self.exact("accTitle", p);
                if !title && !self.exact("accDescr", p) {
                    return false;
                }
                let s = self.spaces(p + 8);
                let c = self.at(s);
                if c == b':' || (!title && c == b'{') {
                    self.emit(T::Acc, p, s + 1);
                    return true;
                }
                false
            }
            b'e' => {
                if !self.keyword("end", p) {
                    return false;
                }
                let e = self.spaces(p + 3);
                self.emit(T::End, p, e);
                true
            }
            _ => false,
        }
    }

    fn kw_token(&mut self, w: &str, k: T) -> bool {
        if !self.keyword(w, self.p) {
            return false;
        }
        self.emit(k, self.p, self.p + w.len());
        true
    }

    fn initial(&mut self, c: u8) -> Option<()> {
        let p = self.p;
        if c == b'b' {
            if self.keyword("block-beta", p) {
                self.emit(T::Block, p, p + 10);
                return Some(());
            }
            if self.exact("block", p) {
                if self.at(p + 5) == b':' {
                    self.emit(T::IdBlock, p, p + 6);
                    return Some(());
                }
                if !is_word(self.at(p + 5)) {
                    self.emit(T::Block, p, p + 5);
                    return Some(());
                }
            }
        }
        let sl = self.space_len(p);
        if sl > 0 {
            self.p = self.spaces(p);
            return Some(());
        }
        if c == b'"' {
            self.quote(c, None);
            return Some(());
        }
        if matches!(c, b'c' | b's' | b'd' | b'l' | b'i' | b'a' | b'e') && self.statements(c) {
            return Some(());
        }
        if matches!(c, b'-' | b'(' | b')' | b'>' | b'{' | b'[' | b'<') {
            if c == b'<' {
                if self.at(p + 1) == b'[' {
                    self.begin(T::BlockArrowStart, p + 2, S::BlockArrow);
                    return Some(());
                }
            } else {
                let o = self.opener(c, self.at(p + 1), self.at(p + 2));
                if o > 0 {
                    self.begin(T::NodeDStart, p + o, S::Node);
                    return Some(());
                }
            }
        }
        if !self.id_stop(p) {
            let mut e = p + 1;
            while e < self.n && !self.id_stop(e) {
                e += 1;
            }
            self.emit(T::NodeId, p, e);
            return Some(());
        }
        if self.link(true) {
            return Some(());
        }
        if c == b':' {
            let d = self.digits(p + 1);
            if d > p + 1 {
                self.emit(T::Size, p, d);
                return Some(());
            }
        }
        None
    }

    fn step(&mut self) -> Option<()> {
        let p = self.p;
        let c = self.b[p];
        match self.state {
            S::Initial => return self.initial(c),
            S::Str => {
                if c == b'"' {
                    self.p = p + 1;
                    self.state = self.stack.pop().unwrap_or(S::Initial);
                } else {
                    let e = self.text[p..].find('"').map_or(self.n, |x| p + x);
                    self.emit(T::Str, p, e);
                }
            }
            S::MdStr => {
                if c != b'`' && c != b'"' {
                    let mut e = p + 1;
                    while e < self.n && self.b[e] != b'`' && self.b[e] != b'"' {
                        e += 1;
                    }
                    self.emit(T::MdStr, p, e);
                } else if c == b'`' && self.at(p + 1) == b'"' {
                    self.p = p + 2;
                    self.state = self.stack.pop().unwrap_or(S::Initial);
                } else {
                    return None;
                }
            }
            S::Node => {
                let close = self.closer(c, self.at(p + 1), self.at(p + 2));
                if close > 0 {
                    self.pop(T::NodeDEnd, p + close);
                } else if !self.quote(c, None) {
                    return None;
                }
            }
            S::BlockArrow => {
                if self.quote(c, None) {
                    return Some(());
                }
                if c == b']' && self.at(p + 1) == b'>' {
                    let s = self.spaces(p + 2);
                    if self.at(s) == b'(' {
                        self.p = s + 1;
                        self.state = S::ArrowDir;
                        return Some(());
                    }
                }
                return None;
            }
            S::ArrowDir => {
                let s = self.spaces(if c == b',' { p + 1 } else { p });
                let len = match self.at(s) {
                    b'r' => if self.exact("right", s) { 5 } else { 0 },
                    b'l' => if self.exact("left", s) { 4 } else { 0 },
                    b'x' | b'y' => 1,
                    b'u' => if self.exact("up", s) { 2 } else { 0 },
                    b'd' => if self.exact("down", s) { 4 } else { 0 },
                    _ => 0,
                };
                if len > 0 {
                    let e = self.spaces(s + len);
                    self.emit(T::Dir, p, e);
                } else if c == b')' {
                    let e = self.spaces(p + 1);
                    self.emit(T::BlockArrowEnd, p, e);
                    // jison pops twice: out of ARROW_DIR, then out of BLOCK_ARROW
                    self.stack.pop();
                    self.state = self.stack.pop().unwrap_or(S::Initial);
                } else {
                    return None;
                }
            }
            S::LLabel => {
                if self.quote(c, Some(T::LinkLabel)) {
                    return Some(());
                }
                if !self.link(false) {
                    return None;
                }
            }
            S::ClassDef => {
                if let Some(d) = self.keyword_blanks("DEFAULT") {
                    self.swap(T::DefaultClassDefId, d, S::ClassDefId);
                } else {
                    let w = self.word(p);
                    let e = if w > p { self.spaces(w) } else { w };
                    if e > w {
                        self.swap(T::ClassDefId, e, S::ClassDefId);
                    } else {
                        return None;
                    }
                }
            }
            S::Class | S::StyleStmnt => {
                let mut e = self.word(p);
                if e == p {
                    return None;
                }
                while self.at(e) == b',' {
                    let s = self.spaces(e + 1);
                    let w = self.word(s);
                    if w == s {
                        break;
                    }
                    e = w;
                }
                if self.state == S::Class {
                    self.swap(T::ClassEntityIds, e, S::ClassStyle);
                } else {
                    self.swap(T::StyleEntityIds, e, S::StyleDefinition);
                }
            }
            S::ClassDefId | S::ClassStyle | S::StyleDefinition => {
                let kind = match self.state {
                    S::ClassDefId => T::ClassDefStyleOpts,
                    S::ClassStyle => T::StyleClass,
                    _ => T::StyleDefinitionData,
                };
                let e = self.text[p..].find('\n').map_or(self.n, |x| p + x);
                self.pop(kind, e);
            }
        }
        Some(())
    }
}

/// Lex `text`, the diagram's text with the line break appended
pub(crate) fn lex(text: &str) -> Option<Vec<Tok>> {
    let mut lx = Lx { text, b: text.as_bytes(), n: text.len(), out: Vec::with_capacity(text.len() / 3 + 4), stack: Vec::new(), state: S::Initial, p: 0 };
    while lx.p < lx.n {
        lx.step()?;
    }
    // at the end jison tries its rules once more on the empty input: only INITIAL's `<<EOF>>`
    // gives a token the grammar can use, anywhere else the text ends inside something
    if lx.state != S::Initial {
        return None;
    }
    let n = lx.n;
    lx.out.push(Tok { kind: T::Eof, a: n, b: n });
    Some(lx.out)
}
