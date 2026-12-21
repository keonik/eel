//! The state diagram lexer: a byte-based port of Mermaid 13's state lexer (`diagram-state`
//! `lexer.ts`), which mirrors the start conditions of Mermaid 12's `stateDiagram.jison`. Per start
//! condition the first rule that matches wins; every rule is case-insensitive (ASCII); rules that
//! look ahead along a line keep the next match found as a memo, so lexing is linear.
//!
//! It reads the text Mermaid's lexer read (see `prep`) and returns only the tokens the parser
//! uses (what jison returned): text consumed without a token (the `state` keyword, quotes, the
//! `<<fork>>` marker, `end note`, ...) and comments are not returned. Where Mermaid's lexer threw
//! or wrote an error token, the result is an error: such a text is rejected.

use crate::shared::yaml::is_js_space;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum K {
    Sd,
    EndOfInput,
    Newline,
    Click,
    Href,
    Str,
    Default,
    DirTB,
    DirBT,
    DirRL,
    DirLR,
    Scale,
    Width,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    ClassDef,
    DefaultClassDefId,
    ClassDefId,
    ClassDefStyleOpts,
    Class,
    ClassEntityIds,
    StyleClass,
    Style,
    StyleIds,
    StyleDefStyleOpts,
    Fork,
    Join,
    Choice,
    As,
    Id,
    StateDescr,
    CompositeState,
    MultiWordState,
    StructStart,
    StructStop,
    Note,
    LeftOf,
    RightOf,
    NoteText,
    HideEmpty,
    EdgeState,
    Descr,
    Arrow,
    Concurrent,
    StyleSeparator,
    Embed,
    EmbedId,
    EmbedTitle,
    EmbedOpen,
    EmbedBody,
    EmbedEnd,
    EmbedFold,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub k: K,
    pub a: u32,
    pub b: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Struct,
    State,
    StateString,
    StateId,
    Scale,
    AccTitle,
    AccDescr,
    AccDescrMl,
    ClassDef,
    ClassDefId,
    Class,
    ClassStyle,
    Style,
    StyleDefStyles,
    Note,
    NoteId,
    NoteText,
    FloatingNote,
    FloatingNoteId,
}

const DIRECTIONS: [&[u8]; 4] = [b"tb", b"bt", b"rl", b"lr"];
const DIRECTION_KINDS: [K; 4] = [K::DirTB, K::DirBT, K::DirRL, K::DirLR];
const MARKERS: [&[u8]; 6] = [b"<<fork>>", b"<<join>>", b"<<choice>>", b"[[fork]]", b"[[join]]", b"[[choice]]"];
const MARKER_KINDS: [K; 6] = [K::Fork, K::Join, K::Choice, K::Fork, K::Join, K::Choice];

/// The next match of a search at or after a position, remembered as Mermaid's lexer does: the
/// answer stays in use while it is not before the position asked about (and "none" stays none)
#[derive(Clone, Copy)]
struct Memo {
    at: Option<usize>,
    set: bool,
}

impl Memo {
    const NEW: Memo = Memo { at: None, set: false };
    /// `Some(answer)` when the memo is still in use for `from`
    fn get(&self, from: usize) -> Option<Option<usize>> {
        if !self.set {
            return None;
        }
        match self.at {
            None => Some(None),
            Some(x) if x >= from => Some(Some(x)),
            _ => None,
        }
    }
    fn put(&mut self, at: Option<usize>) -> Option<usize> {
        *self = Memo { at, set: true };
        at
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() {
        return None;
    }
    let n = needle.len();
    if n == 0 {
        return Some(from);
    }
    let first = needle[0];
    let mut i = from;
    while i + n <= hay.len() {
        match hay[i..hay.len() - n + 1].iter().position(|&c| c == first) {
            None => return None,
            Some(p) => {
                i += p;
                if &hay[i..i + n] == needle {
                    return Some(i);
                }
                i += 1;
            }
        }
    }
    None
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

pub(crate) struct Lexer<'a> {
    t: &'a str,
    b: &'a [u8],
    lower: Vec<u8>,
    n: usize,
    pub toks: Vec<Tok>,
    stack: Vec<S>,
    state: S,
    p: usize,
    le_at: isize,
    direction_at: [Memo; 4],
    marker_at: [Memo; 6],
    end_note_none_from: usize,
    brace_at: Memo,
    quote_at: Memo,
    percent_at: Memo,
}

type R<T> = Result<T, String>;

/// Lex the prepared text (it ends in a line break).
pub(crate) fn lex(text: &str) -> R<Vec<Tok>> {
    let mut lx = Lexer {
        t: text,
        b: text.as_bytes(),
        lower: text.as_bytes().to_ascii_lowercase(),
        n: text.len(),
        toks: Vec::with_capacity(text.len() / 4 + 8),
        stack: vec![S::Initial],
        state: S::Initial,
        p: 0,
        le_at: -1,
        direction_at: [Memo::NEW; 4],
        marker_at: [Memo::NEW; 6],
        end_note_none_from: usize::MAX,
        brace_at: Memo::NEW,
        quote_at: Memo::NEW,
        percent_at: Memo::NEW,
    };
    while lx.p < lx.n {
        lx.step()?;
    }
    lx.at_end();
    Ok(lx.toks)
}

impl<'a> Lexer<'a> {

    fn emit(&mut self, k: K, a: usize, b: usize) {
        self.toks.push(Tok { k, a: a as u32, b: b as u32 });
    }

    fn token(&mut self, k: K, end: usize) {
        self.emit(k, self.p, end);
        self.p = end;
    }

    /// `[a, b)` trimmed of blanks (jison's `yytext.trim()`)
    fn emit_trimmed(&mut self, k: K, mut a: usize, mut b: usize) {
        loop {
            let s = self.sp(a);
            if a < b && s > 0 {
                a += s;
            } else {
                break;
            }
        }
        while b > a {
            match self.t[..b].chars().next_back() {
                Some(c) if is_js_space(c) => b -= c.len_utf8(),
                _ => break,
            }
        }
        self.emit(k, a, b);
    }

    fn push(&mut self, s: S) {
        self.stack.push(s);
        self.state = s;
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        self.state = *self.stack.last().unwrap_or(&S::Initial);
    }

    fn code(&self, i: usize) -> u8 {
        self.b.get(i).copied().unwrap_or(0)
    }

    /// the length of the JS whitespace character at `i`, or 0
    fn sp(&self, i: usize) -> usize {
        match self.b.get(i) {
            None => 0,
            Some(&c) if c < 0x80 => (c == b' ' || (9..=13).contains(&c)) as usize,
            Some(&c) if c >= 0xC0 => {
                let ch = self.t[i..].chars().next().unwrap();
                if is_js_space(ch) { ch.len_utf8() } else { 0 }
            }
            _ => 0,
        }
    }

    fn spaces(&self, mut i: usize) -> usize {
        loop {
            let s = self.sp(i);
            if s == 0 {
                return i;
            }
            i += s;
        }
    }

    /// what regex `.` does not match: LF, CR, U+2028, U+2029
    fn is_line_end(&self, i: usize) -> bool {
        match self.b.get(i) {
            Some(b'\n') | Some(b'\r') => true,
            Some(0xE2) => self.b.get(i + 1) == Some(&0x80) && matches!(self.b.get(i + 2), Some(0xA8) | Some(0xA9)),
            _ => false,
        }
    }

    /// the first line end at or after `from`; the answer is kept for later calls as long as it is
    /// not before them, as Mermaid's lexer keeps it
    fn line_end(&mut self, from: usize) -> usize {
        if self.le_at >= from as isize {
            return self.le_at as usize;
        }
        let mut i = from;
        while i < self.n && !self.is_line_end(i) {
            i += 1;
        }
        self.le_at = i as isize;
        i
    }

    /// the next `\n` at or after `i` (the text always ends in one)
    fn next_lf(&self, i: usize) -> usize {
        if i >= self.n {
            return self.n;
        }
        self.b[i..].iter().position(|&c| c == b'\n').map_or(self.n, |k| i + k)
    }

    /// end of the entity `#name;` at `i`, or None
    fn entity_end(&self, i: usize) -> Option<usize> {
        if self.code(i) != b'#' {
            return None;
        }
        let mut j = i + 1;
        while is_word(self.code(j)) {
            j += 1;
        }
        if j > i + 1 && self.code(j) == b';' { Some(j + 1) } else { None }
    }

    /// after `i`, the end of one unit of `[^:\n;]` (an entity counts as one), or None
    fn text_unit(&self, i: usize) -> Option<usize> {
        if i >= self.n {
            return None;
        }
        let c = self.b[i];
        if c == b':' || c == b'\n' || c == b';' {
            return None;
        }
        Some(self.entity_end(i).unwrap_or(i + 1))
    }

    /// `#…` and `%%(?!{)…` comments: the end of the comment at `p`
    fn comment(&self) -> Option<usize> {
        let c = self.code(self.p);
        let is_hash = c == b'#' && self.entity_end(self.p).is_none();
        let is_pct = c == b'%' && self.code(self.p + 1) == b'%' && self.code(self.p + 2) != b'{';
        if is_hash || is_pct { Some(self.next_lf(self.p)) } else { None }
    }

    /// `((?!\n)\s)+`: the end of same-line blanks at `p`
    fn blanks(&self) -> Option<usize> {
        let mut i = self.p;
        while i < self.n && self.code(i) != b'\n' {
            let s = self.sp(i);
            if s == 0 {
                break;
            }
            i += s;
        }
        if i > self.p { Some(i) } else { None }
    }

    /// jison's `processId`: an id holding `%%` ends before it, and the rest is lexed again; an id
    /// that starts with `%%` is dropped. Returns false when dropped.
    fn process_id(&mut self, k: K, a: usize, b: usize) -> bool {
        let at = match self.percent_at.get(a) {
            Some(x) => x,
            None => {
                let r = find(self.b, b"%%", a);
                self.percent_at.put(r)
            }
        };
        if at == Some(a) && b > a {
            self.p = b;
            return false;
        }
        let end = match at {
            Some(x) if x < b => x,
            _ => b,
        };
        self.emit(k, a, end);
        self.p = end;
        true
    }

    fn next_direction(&mut self, d: usize, from: usize) -> Option<usize> {
        if let Some(r) = self.direction_at[d].get(from) {
            return r;
        }
        let xx = DIRECTIONS[d];
        let mut k = find(&self.lower, b"direction", from);
        while let Some(at) = k {
            let i = at + 9;
            if self.sp(i) > 0 {
                let j = self.spaces(i);
                if self.lower[j..].starts_with(xx) {
                    return self.direction_at[d].put(Some(at));
                }
            }
            k = find(&self.lower, b"direction", at + 1);
        }
        self.direction_at[d].put(None)
    }

    /// `.*direction\s+XX[^\n]*` (XX in rule order): the kind and end at `p`
    fn direction(&mut self) -> Option<(K, usize)> {
        let le = self.line_end(self.p);
        for d in 0..4 {
            let Some(mut q) = self.next_direction(d, self.p) else { continue };
            if q >= le {
                continue;
            }
            // `.*` is greedy: the last one on the line
            let mut r = self.next_direction(d, q + 1);
            while let Some(x) = r {
                if x >= le {
                    break;
                }
                q = x;
                r = self.next_direction(d, x + 1);
            }
            let i = self.spaces(q + 9);
            return Some((DIRECTION_KINDS[d], self.next_lf(i + 2)));
        }
        None
    }

    fn next_marker(&mut self, m: usize, from: usize) -> Option<usize> {
        if let Some(r) = self.marker_at[m].get(from) {
            return r;
        }
        let r = find(&self.lower, MARKERS[m], from);
        self.marker_at[m].put(r)
    }

    /// a case-insensitive literal at `p`; `\b` after it when it ends in a word character
    fn lit(&self, word: &[u8], boundary: bool) -> Option<usize> {
        let e = self.p + word.len();
        if e > self.n || &self.lower[self.p..e] != word {
            return None;
        }
        if boundary && is_word(self.code(e)) {
            return None;
        }
        Some(e)
    }

    /// literal then `\s+`
    fn lit_space(&self, word: &[u8]) -> Option<usize> {
        let e = self.lit(word, false)?;
        let s = self.spaces(e);
        if s > e { Some(s) } else { None }
    }

    fn step(&mut self) -> R<()> {
        match self.state {
            S::Initial => self.initial(),
            S::Struct => self.struct_(),
            S::State => self.state_rules(),
            _ => self.leaf(),
        }
    }

    fn error<T>(&self, what: &str) -> R<T> {
        Err(format!("Unexpected text at offset {} ({what}).", self.p))
    }

    /// `classDef`, `class`, `style` (INITIAL and struct)
    fn statements(&mut self) -> bool {
        if let Some(e) = self.lit_space(b"classdef") {
            self.token(K::ClassDef, e);
            self.push(S::ClassDef);
        } else if let Some(e) = self.lit_space(b"class") {
            self.token(K::Class, e);
            self.push(S::Class);
        } else if let Some(e) = self.lit_space(b"style") {
            self.token(K::Style, e);
            self.push(S::Style);
        } else {
            return false;
        }
        true
    }

    fn state_keyword(&mut self) -> bool {
        match self.lit_space(b"state") {
            Some(e) => {
                // the keyword is no token
                self.p = e;
                self.push(S::State);
                true
            }
            None => false,
        }
    }

    fn note(&mut self) -> bool {
        match self.lit_space(b"note") {
            Some(e) => {
                self.token(K::Note, e);
                self.push(S::Note);
                true
            }
            None => false,
        }
    }

    /// `[*]`, the id, the description, `-->`, (`--` in struct), `:::`, in that order
    fn edges(&mut self, in_struct: bool) -> R<bool> {
        let p = self.p;
        let c = self.code(p);
        if self.b[p..].starts_with(b"[*]") {
            self.token(K::EdgeState, p + 3);
            return Ok(true);
        }
        let mut i = p;
        while i < self.n {
            let x = self.b[i];
            if x == b':' || x == b'\n' || x == b'-' || x == b'{' || self.sp(i) > 0 {
                break;
            }
            // `id@{ … }`; `a@b` stays one id
            if x == b'@' && self.code(i + 1) == b'{' {
                break;
            }
            i += 1;
        }
        if i > p {
            self.process_id(K::Id, p, i);
            return Ok(true);
        }
        if let Some(e) = self.descr() {
            self.emit_trimmed(K::Descr, p, e);
            self.p = e;
            return Ok(true);
        }
        if c == b'-' && self.b[p..].starts_with(b"-->") {
            self.token(K::Arrow, p + 3);
        } else if in_struct && c == b'-' && self.code(p + 1) == b'-' {
            self.token(K::Concurrent, p + 2);
        } else if self.b[p..].starts_with(b":::") {
            self.token(K::StyleSeparator, p + 3);
        } else if self.b[p..].starts_with(b"@{") {
            // `@{ … }` folding a block: up to the first `}` on the line, or to its end
            let mut e = p + 2;
            while e < self.n && self.b[e] != b'}' && self.b[e] != b'\n' {
                e += 1;
            }
            if self.code(e) == b'}' {
                e += 1;
            }
            self.token(K::EmbedFold, e);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// `\s*:(?:[^:\n;]|:[^:\n;])+`: its end at `p`
    fn descr(&self) -> Option<usize> {
        let mut i = self.spaces(self.p);
        if self.code(i) != b':' {
            return None;
        }
        i += 1;
        let mut units = 0;
        loop {
            let mut e = self.text_unit(i);
            if e.is_none() && self.code(i) == b':' {
                e = self.text_unit(i + 1);
            }
            match e {
                Some(e) => {
                    i = e;
                    units += 1;
                }
                None => break,
            }
        }
        if units > 0 { Some(i) } else { None }
    }

    /// `"[^"]*"`: its end at `p`
    fn string(&mut self) -> Option<usize> {
        let p = self.p;
        if self.code(p) != b'"' {
            return None;
        }
        let at = match self.quote_at.get(p + 1) {
            Some(x) => x,
            None => {
                let r = find(self.b, b"\"", p + 1);
                self.quote_at.put(r)
            }
        };
        at.map(|k| k + 1)
    }

    /// INITIAL's first rules: `click`, `href`, a string, `default`, the `direction` lines
    fn initial_head(&mut self) -> bool {
        let p = self.p;
        if let Some(e) = self.lit(b"click", true) {
            self.token(K::Click, e);
        } else if let Some(e) = self.lit(b"href", true) {
            self.token(K::Href, e);
        } else if let Some(e) = self.string() {
            self.token(K::Str, e);
        } else if let Some(e) = self.lit(b"default", true) {
            self.token(K::Default, e);
        } else {
            match self.direction() {
                Some((k, e)) => self.token(k, e),
                None => return false,
            }
        }
        self.p > p
    }

    fn initial(&mut self) -> R<()> {
        let p = self.p;
        let c = self.code(p);
        if c == b'm' && self.embed()? {
            return Ok(());
        }
        if self.initial_head() {
            return Ok(());
        }
        if c == b'\n' {
            let mut i = p;
            while self.code(i) == b'\n' {
                i += 1;
            }
            self.token(K::Newline, i);
            return Ok(());
        }
        if self.sp(p) > 0 {
            self.p = self.spaces(p);
            return Ok(());
        }
        if let Some(e) = self.comment() {
            self.p = e;
            return Ok(());
        }
        if let Some(e) = self.lit_space(b"scale") {
            self.token(K::Scale, e);
            self.push(S::Scale);
            return Ok(());
        }
        // accTitle\s*:\s*
        if let Some(e) = self.lit(b"acctitle", false) {
            let j = self.spaces(e);
            if self.code(j) == b':' {
                let e = self.spaces(j + 1);
                self.token(K::AccTitle, e);
                self.push(S::AccTitle);
                return Ok(());
            }
        }
        if let Some(e) = self.lit(b"accdescr", false) {
            let j = self.spaces(e);
            if self.code(j) == b':' {
                let e = self.spaces(j + 1);
                self.token(K::AccDescr, e);
                self.push(S::AccDescr);
                return Ok(());
            }
            if self.code(j) == b'{' {
                // `accDescr {` is no token
                self.p = self.spaces(j + 1);
                self.push(S::AccDescrMl);
                return Ok(());
            }
        }
        if self.statements() || self.state_keyword() {
            return Ok(());
        }
        if c == b'{' {
            self.token(K::StructStart, p + 1);
            self.pop();
            self.push(S::Struct);
            return Ok(());
        }
        if self.note() {
            return Ok(());
        }
        if let Some(e) = self.lit(b"statediagram", false) {
            // `stateDiagram\s+` or `stateDiagram-v2\s+`
            let s = self.spaces(e);
            if s > e {
                self.token(K::Sd, s);
                return Ok(());
            }
            if self.lower[e..].starts_with(b"-v2") {
                let s = self.spaces(e + 3);
                if s > e + 3 {
                    self.token(K::Sd, s);
                    return Ok(());
                }
            }
        }
        if let Some(e) = self.lit(b"hide empty description", true) {
            self.token(K::HideEmpty, e);
            return Ok(());
        }
        if self.edges(false)? {
            return Ok(());
        }
        self.error("unexpected character")
    }

    fn struct_(&mut self) -> R<()> {
        let p = self.p;
        let c = self.code(p);
        if let Some(e) = self.blanks() {
            self.p = e;
            return Ok(());
        }
        if let Some(e) = self.comment() {
            self.p = e;
            return Ok(());
        }
        if c == b'm' && self.embed()? {
            return Ok(());
        }
        if self.statements() || self.state_keyword() {
            return Ok(());
        }
        if let Some((k, e)) = self.direction() {
            self.token(k, e);
            return Ok(());
        }
        if c == b'}' {
            self.token(K::StructStop, p + 1);
            self.pop();
            return Ok(());
        }
        if c == b'\n' {
            self.p += 1;
            return Ok(());
        }
        if self.note() || self.edges(true)? {
            return Ok(());
        }
        self.error("unexpected character")
    }

    /// `mermaid <id>["Title"] {` opening a block: `mermaid` first on its line, a blank, and the
    /// line ends in `{`; the body is one token, never lexed as state syntax.
    fn embed(&mut self) -> R<bool> {
        let p = self.p;
        let mut i = p;
        while i > 0 && is_blank(self.b[i - 1]) {
            i -= 1;
        }
        if i > 0 && self.b[i - 1] != b'\n' {
            return Ok(false);
        }
        let le = self.next_lf(p);
        // openerBrace
        if !self.b[p..].starts_with(b"mermaid") || !is_blank(self.code(p + 7)) {
            return Ok(false);
        }
        let mut last = le - 1;
        while last > p + 7 && is_blank(self.b[last]) {
            last -= 1;
        }
        if self.b[last] != b'{' {
            return Ok(false);
        }
        let mut id = p + 7;
        while id < last && is_blank(self.b[id]) {
            id += 1;
        }
        if id == last {
            return Ok(false);
        }
        self.emit(K::Embed, p, p + 7);
        // the opener between `mermaid` and its `{`: the id, then `["Title"]`
        let mut from = p + 7;
        while is_blank(self.code(from)) {
            from += 1;
        }
        let mut i = from;
        while i < last && self.b[i] != b'[' && !is_blank(self.b[i]) {
            i += 1;
        }
        if i > from {
            self.emit(K::EmbedId, from, i);
        }
        if self.code(i) == b'[' {
            let mut k = i + 1;
            if self.code(k) == b'"' {
                k += 1;
                while k < last && self.b[k] != b'"' {
                    k += 1;
                }
                k += 1;
            }
            while k < last && self.b[k] != b']' {
                k += 1;
            }
            if k < last {
                self.emit(K::EmbedTitle, i, k + 1);
                i = k + 1;
            }
        }
        while i < last && is_blank(self.b[i]) {
            i += 1;
        }
        if i < last {
            self.p = i;
            return self.error("block opener");
        }
        self.emit(K::EmbedOpen, last, last + 1);
        self.embed_body(le + 1);
        Ok(true)
    }

    /// `endsInBrace`: whether the line `[a, e)` ends in a `{` outside a `"…"` string
    fn ends_in_brace(&self, a: usize, e: usize) -> bool {
        let mut quoted = false;
        let mut last = 0u8;
        let mut last_quoted = false;
        let mut j = a;
        while j < e {
            let c = self.b[j];
            if c == b'"' {
                quoted = !quoted;
            }
            let s = self.sp(j);
            if s == 0 {
                // continuation bytes of a non-space character count as that character
                if c & 0xC0 != 0x80 {
                    last = c;
                    last_quoted = quoted;
                } else {
                    last = 0xFF;
                }
                j += 1;
            } else {
                j += s;
            }
        }
        last == b'{' && !last_quoted
    }

    /// the start of the line whose `}` closes the block whose body starts at line `s`
    fn closing_line(&self, s: usize) -> Option<usize> {
        let mut depth = 1;
        let mut line = s;
        while line < self.n {
            let mut e = line;
            while e < self.n && self.b[e] != b'\n' && self.b[e] != b'\r' {
                e += 1;
            }
            let mut a = line;
            while a < e && is_blank(self.b[a]) {
                a += 1;
            }
            if self.code(a) == b'}' {
                depth -= 1;
                if depth == 0 {
                    return Some(line);
                }
            }
            if self.ends_in_brace(a, e) {
                depth += 1;
            }
            line = e + if self.code(e) == b'\r' && self.code(e + 1) == b'\n' { 2 } else { 1 };
        }
        None
    }

    fn embed_body(&mut self, s: usize) {
        match self.closing_line(s) {
            None => {
                self.emit(K::EmbedBody, s.min(self.n), self.n);
                self.p = self.n;
            }
            Some(line) => {
                let mut a = line;
                while is_blank(self.code(a)) {
                    a += 1;
                }
                self.emit(K::EmbedBody, s, line);
                self.emit(K::EmbedEnd, a, a + 1);
                self.p = a + 1;
            }
        }
    }

    fn state_rules(&mut self) -> R<()> {
        let p = self.p;
        let c = self.code(p);
        if let Some(e) = self.blanks() {
            self.p = e;
            return Ok(());
        }
        if let Some(e) = self.comment() {
            self.p = e;
            return Ok(());
        }
        let le = self.line_end(p);
        for m in 0..MARKERS.len() {
            let Some(mut q) = self.next_marker(m, p) else { continue };
            if q >= le {
                continue;
            }
            let mut r = self.next_marker(m, q + 1);
            while let Some(x) = r {
                if x >= le {
                    break;
                }
                q = x;
                r = self.next_marker(m, x + 1);
            }
            let end = q + MARKERS[m].len();
            self.emit_trimmed(MARKER_KINDS[m], p, q);
            self.p = end;
            self.pop();
            return Ok(());
        }
        if c == b'"' {
            self.p = p + 1;
            self.push(S::StateString);
            return Ok(());
        }
        // `\s*as\s+`
        {
            let s = self.spaces(p);
            if self.lower[s..].starts_with(b"as") {
                let e = self.spaces(s + 2);
                if e > s + 2 {
                    self.token(K::As, e);
                    self.push(S::StateId);
                    return Ok(());
                }
            }
        }
        if let Some(e) = self.multi_word() {
            self.token(K::MultiWordState, e);
            return Ok(());
        }
        let mut i = p;
        while i < self.n && self.b[i] != b'{' && self.sp(i) == 0 {
            i += 1;
        }
        if i > p {
            self.token(K::CompositeState, i);
            return Ok(());
        }
        if c == b'\n' {
            self.p += 1;
            self.pop();
            return Ok(());
        }
        if c == b'{' {
            self.token(K::StructStart, p + 1);
            self.pop();
            self.push(S::Struct);
            return Ok(());
        }
        self.error("state")
    }

    /// `\w+\s+\w+.*?\{` (Mermaid 12 throws "State name must be a single word"): the offset of the
    /// `{`, which is left to open the struct
    fn multi_word(&mut self) -> Option<usize> {
        let mut i = self.p;
        while is_word(self.code(i)) {
            i += 1;
        }
        if i == self.p || self.sp(i) == 0 {
            return None;
        }
        i = self.spaces(i);
        if !is_word(self.code(i)) {
            return None;
        }
        let k = match self.brace_at.get(i + 1) {
            Some(x) => x,
            None => {
                let r = find(self.b, b"{", i + 1);
                self.brace_at.put(r)
            }
        };
        // the line end is only asked for when there is a `{` at all: asking moves the memo
        match k {
            Some(k) if k < self.line_end(i) => Some(k),
            _ => None,
        }
    }

    /// the states that read one value, a keyword or a name
    fn leaf(&mut self) -> R<()> {
        let k = match self.state {
            S::AccTitle => Some(K::AccTitleValue),
            S::AccDescr => Some(K::AccDescrValue),
            S::ClassDefId => Some(K::ClassDefStyleOpts),
            S::ClassStyle => Some(K::StyleClass),
            S::StyleDefStyles => Some(K::StyleDefStyleOpts),
            _ => None,
        };
        if let Some(k) = k {
            // `[^\n]*`, then back to the state below
            let e = self.next_lf(self.p);
            self.token(k, e);
            self.pop();
            return Ok(());
        }
        let p = self.p;
        let c = self.code(p);
        match self.state {
            S::StateId => {
                // `[^\n\{]*`, then `processId`
                let mut i = p;
                while i < self.n && self.b[i] != b'\n' && self.b[i] != b'{' {
                    i += 1;
                }
                if self.process_id(K::Id, p, i) {
                    self.pop();
                }
            }
            S::StateString => {
                if c == b'"' {
                    self.p = p + 1;
                    self.pop();
                } else {
                    let e = self.up_to(b'"');
                    self.token(K::StateDescr, e);
                }
            }
            S::Scale => self.scale()?,
            S::AccDescrMl => {
                if c == b'}' {
                    self.p = p + 1;
                    self.pop();
                } else {
                    let e = self.up_to(b'}');
                    self.token(K::AccDescrMultilineValue, e);
                }
            }
            S::ClassDef | S::Class | S::Style => self.style_names()?,
            S::Note => self.note_side()?,
            S::NoteId => self.note_id()?,
            S::NoteText => self.note_text()?,
            S::FloatingNote => {
                // `\s*as\s*`
                let s = self.spaces(p);
                if self.lower[s..].starts_with(b"as") {
                    let e = self.spaces(s + 2);
                    self.token(K::As, e);
                    self.pop();
                    self.push(S::FloatingNoteId);
                } else if c == b'"' {
                    self.p = p + 1;
                } else {
                    let e = self.up_to(b'"');
                    self.token(K::NoteText, e);
                }
            }
            S::FloatingNoteId => {
                let e = self.next_lf(p);
                if self.process_id(K::Id, p, e) {
                    self.pop();
                }
            }
            _ => return self.error("state"),
        }
        Ok(())
    }

    /// SCALE: `\d+` (WIDTH), or `\s+width\b`, which leaves it
    fn scale(&mut self) -> R<()> {
        let p = self.p;
        if self.code(p).is_ascii_digit() {
            let mut i = p;
            while self.code(i).is_ascii_digit() {
                i += 1;
            }
            self.token(K::Width, i);
            return Ok(());
        }
        let s = self.spaces(p);
        if s > p && self.lower[s..].starts_with(b"width") && !is_word(self.code(s + 5)) {
            self.p = s + 5;
            self.pop();
            return Ok(());
        }
        self.error("scale")
    }

    /// the names after `classDef`, `class` and `style`; then the rest of the line
    fn style_names(&mut self) -> R<()> {
        let next;
        match self.state {
            S::ClassDef => {
                next = S::ClassDefId;
                if let Some(e) = self.lit_space(b"default") {
                    self.token(K::DefaultClassDefId, e);
                } else {
                    // `\w+\s+`
                    let mut i = self.p;
                    while is_word(self.code(i)) {
                        i += 1;
                    }
                    let e = self.spaces(i);
                    if i == self.p || e == i {
                        return self.error("classDef");
                    }
                    self.token(K::ClassDefId, e);
                }
            }
            S::Class => {
                next = S::ClassStyle;
                match self.class_ids() {
                    Some(e) => self.token(K::ClassEntityIds, e),
                    None => return self.error("class"),
                }
            }
            _ => {
                next = S::StyleDefStyles;
                // `[\w,]+\s+`
                let mut i = self.p;
                while is_word(self.code(i)) || self.code(i) == b',' {
                    i += 1;
                }
                let e = self.spaces(i);
                if i == self.p || e == i {
                    return self.error("style");
                }
                self.token(K::StyleIds, e);
            }
        }
        self.pop();
        self.push(next);
        Ok(())
    }

    /// `[^x]*` from `p`: the next `x`, or the end
    fn up_to(&self, x: u8) -> usize {
        self.b[self.p..].iter().position(|&c| c == x).map_or(self.n, |k| self.p + k)
    }

    /// `\w+(?:,\s*\w+)*`: its end at `p`
    fn class_ids(&self) -> Option<usize> {
        let mut i = self.p;
        while is_word(self.code(i)) {
            i += 1;
        }
        if i == self.p {
            return None;
        }
        loop {
            if self.code(i) != b',' {
                return Some(i);
            }
            let mut j = self.spaces(i + 1);
            if !is_word(self.code(j)) {
                return Some(i);
            }
            while is_word(self.code(j)) {
                j += 1;
            }
            i = j;
        }
    }

    fn note_side(&mut self) -> R<()> {
        let p = self.p;
        if let Some(e) = self.lit(b"left of", true) {
            self.token(K::LeftOf, e);
        } else if let Some(e) = self.lit(b"right of", true) {
            self.token(K::RightOf, e);
        } else if self.code(p) == b'"' {
            self.p = p + 1;
            self.pop();
            self.push(S::FloatingNote);
            return Ok(());
        } else {
            return self.error("note");
        }
        self.pop();
        self.push(S::NoteId);
        Ok(())
    }

    /// the offset after `units` UTF-16 units from `p` (a character cut in two goes whole)
    fn skip_units(&self, p: usize, units: usize) -> usize {
        let mut i = p;
        let mut left = units as isize;
        while left > 0 && i < self.n {
            let ch = self.t[i..].chars().next().unwrap();
            i += ch.len_utf8();
            left -= ch.len_utf16() as isize;
        }
        i
    }

    /// `\s*[^:\n\s\-]+`, then `processId`
    fn note_id(&mut self) -> R<()> {
        let p = self.p;
        let s = self.spaces(p);
        let mut i = s;
        while i < self.n {
            let x = self.b[i];
            if x == b':' || x == b'\n' || x == b'-' || self.sp(i) > 0 {
                break;
            }
            i += 1;
        }
        if i == s {
            return self.error("note");
        }
        if !self.process_id(K::Id, p, i) {
            return Ok(());
        }
        self.pop();
        self.push(S::NoteText);
        Ok(())
    }

    fn note_text(&mut self) -> R<()> {
        let p = self.p;
        // `\s*:[^:\n;]+`, image `substr(2).trim()`
        let i = self.spaces(p);
        if self.code(i) == b':' {
            let mut j = i + 1;
            while let Some(e) = self.text_unit(j) {
                j = e;
            }
            if j > i + 1 {
                let from = self.skip_units(p, 2).min(j);
                self.emit_trimmed(K::NoteText, from, j);
                self.p = j;
                self.pop();
                return Ok(());
            }
        }
        // `[\s\S]*?\n\s*end note\b`, image `slice(0, -8).trim()`
        match self.end_note() {
            None => self.error("note"),
            Some(k) => {
                self.emit_trimmed(K::NoteText, p, k);
                self.p = k + 8;
                self.pop();
                Ok(())
            }
        }
    }

    /// the first `end note\b` at or after `p` with a `\n` in the blanks before it
    fn end_note(&mut self) -> Option<usize> {
        let p = self.p;
        if self.end_note_none_from != usize::MAX && self.end_note_none_from <= p {
            return None;
        }
        let mut k = find(&self.lower, b"end note", p);
        while let Some(at) = k {
            if !is_word(self.code(at + 8)) {
                let mut j = at;
                while j > p {
                    match self.t[..j].chars().next_back() {
                        Some(c) if is_js_space(c) => {
                            j -= c.len_utf8();
                            if self.b[j] == b'\n' {
                                return Some(at);
                            }
                        }
                        _ => break,
                    }
                }
            }
            k = find(&self.lower, b"end note", at + 1);
        }
        self.end_note_none_from = p;
        None
    }

    /// the one match jison tries on the empty rest of the text
    fn at_end(&mut self) {
        let n = self.n;
        let k = match self.state {
            S::AccTitle => K::AccTitleValue,
            S::AccDescr => K::AccDescrValue,
            S::ClassDefId => K::ClassDefStyleOpts,
            S::ClassStyle => K::StyleClass,
            S::StyleDefStyles => K::StyleDefStyleOpts,
            S::Initial => K::EndOfInput,
            S::StateId | S::FloatingNoteId => K::Id,
            S::StateString => K::StateDescr,
            S::AccDescrMl => K::AccDescrMultilineValue,
            S::FloatingNote => K::NoteText,
            _ => return,
        };
        self.emit(k, n, n);
    }
}
