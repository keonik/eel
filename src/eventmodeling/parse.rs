//! The event model parser: recursive descent over the lexer's tokens, the rules of Mermaid
//! 12's `event-modeling.langium`, then the model builder. It stops at the first problem:
//! Mermaid rejects the same texts. Whitespace, line breaks included, is not a token, so
//! `eventmodeling tf 01 evt A tf 02 evt B` is two frames.

use std::borrow::Cow;
use std::collections::HashSet;

use super::lex::{K, Tok};
use super::model::*;
use crate::shared::yaml::is_js_space;
use super::Limits;

type R<T> = Result<T, String>;

// `#name;` codes: decoded where a token's text is read, as Mermaid draws them

const LEGACY: [(&str, &str); 20] = [
    ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("nbsp", "\u{a0}"), ("shy", "\u{ad}"), ("copy", "©"), ("reg", "®"), ("deg", "°"), ("plusmn", "±"),
    ("times", "×"), ("divide", "÷"), ("middot", "·"), ("sect", "§"), ("para", "¶"), ("pound", "£"), ("yen", "¥"), ("cent", "¢"), ("laquo", "«"), ("raquo", "»"),
];
const NAMED: &[(&str, &str)] = &[
    ("apos", "'"), ("trade", "™"), ("bull", "•"), ("hellip", "…"), ("ndash", "–"), ("mdash", "—"), ("lsquo", "‘"), ("rsquo", "’"), ("ldquo", "“"), ("rdquo", "”"),
    ("euro", "€"), ("larr", "←"), ("rarr", "→"), ("uarr", "↑"), ("darr", "↓"), ("harr", "↔"), ("rArr", "⇒"), ("lArr", "⇐"), ("hArr", "⇔"), ("ne", "≠"),
    ("le", "≤"), ("ge", "≥"), ("infin", "∞"), ("check", "✓"), ("hearts", "♥"), ("colon", ":"), ("semi", ";"), ("vert", "|"), ("verbar", "|"), ("lpar", "("),
    ("rpar", ")"), ("lsqb", "["), ("rsqb", "]"), ("lcub", "{"), ("rcub", "}"), ("num", "#"), ("excl", "!"), ("quest", "?"), ("commat", "@"), ("equals", "="),
    ("plus", "+"), ("comma", ","), ("period", "."), ("sol", "/"), ("bsol", "\\"), ("grave", "`"), ("lowbar", "_"), ("percnt", "%"), ("dollar", "$"), ("ast", "*"),
];

fn lookup(name: &str) -> Option<&'static str> {
    LEGACY.iter().chain(NAMED.iter()).find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// what `#name;` becomes: the whole name's character, or the longest legacy name's character
/// with the rest of the name and its `;` (`&ampx;` is `&x;`); None for a name Mermaid cannot decode
fn decode_named(name: &str) -> Option<String> {
    if let Some(c) = lookup(name) {
        return Some(c.to_string());
    }
    for n in (2..=name.len()).rev() {
        if !name.is_char_boundary(n) {
            continue;
        }
        if let Some((_, c)) = LEGACY.iter().find(|(l, _)| *l == &name[..n]) {
            return Some(format!("{c}{};", &name[n..]));
        }
    }
    None
}

fn numeric(code: u64) -> char {
    if code > 0 && code <= 0x10ffff && !(0xd800..=0xdfff).contains(&code) { char::from_u32(code as u32).unwrap_or('\u{fffd}') } else { '\u{fffd}' }
}

/// a token's text with each `#name;` / `#123;` written as its character; a name Mermaid cannot
/// decode stays as written
pub(crate) fn display(text: &str) -> Cow<'_, str> {
    if !text.contains('#') {
        return Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::new();
    let mut done = 0;
    let mut changed = false;
    let mut i = 0;
    while let Some(p) = text[i..].find('#') {
        let at = i + p;
        let mut j = at + 1;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        if j > at + 1 && b.get(j) == Some(&b';') {
            let name = &text[at + 1..j];
            let rep = if name.bytes().all(|c| c.is_ascii_digit()) { Some(numeric(name.parse::<u64>().unwrap_or(u64::MAX)).to_string()) } else { decode_named(name) };
            if let Some(r) = rep {
                out.push_str(&text[done..at]);
                out.push_str(&r);
                done = j + 1;
                changed = true;
            }
            i = j + 1;
        } else {
            i = at + 1;
        }
    }
    if !changed {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn js_trim_start(s: &str) -> &str {
    s.trim_start_matches(is_js_space)
}

fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_space)
}

/// `.trim()` and, when two blanks meet, `/[\t ]{2,}/g` as one space
fn one_line(text: &str) -> String {
    let t = js_trim(text);
    collapse_blanks(t)
}

fn collapse_blanks(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut run = 0;
    let mut start = 0;
    for (i, c) in t.char_indices() {
        if c == ' ' || c == '\t' {
            if run == 0 {
                start = i;
            }
            run += 1;
        } else {
            if run > 0 {
                if run >= 2 { out.push(' ') } else { out.push_str(&t[start..i]) }
                run = 0;
            }
            out.push(c);
        }
    }
    if run > 0 {
        if run >= 2 { out.push(' ') } else { out.push_str(&t[start..]) }
    }
    out
}

fn title_value(image: &str) -> String {
    let at = image.find("title").unwrap_or(0) + 5;
    one_line(&image[at..])
}

fn acc_title_value(image: &str) -> String {
    let a = image.find("accTitle").unwrap_or(0);
    let c = image[a..].find(':').map_or(image.len() - 1, |p| a + p);
    one_line(&image[c + 1..])
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `.replace(/^\s*/gm, '')`
fn drop_line_starts(text: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    let n = text.len();
    loop {
        while i < n {
            let c = text[i..].chars().next().unwrap();
            if is_js_space(c) {
                i += c.len_utf8();
            } else {
                break;
            }
        }
        let from = i;
        while i < n {
            let c = text[i..].chars().next().unwrap();
            if is_line_end(c) {
                break;
            }
            i += c.len_utf8();
        }
        if i >= n {
            out.push_str(&text[from..]);
            return out;
        }
        let c = text[i..].chars().next().unwrap();
        i += c.len_utf8();
        out.push_str(&text[from..i]);
    }
}

/// `.replace(/\s+$/gm, '')`: in each whitespace run, the part before its last line end goes
fn drop_line_ends(text: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    let n = text.len();
    while i < n {
        let from = i;
        while i < n {
            let c = text[i..].chars().next().unwrap();
            if is_js_space(c) {
                break;
            }
            i += c.len_utf8();
        }
        out.push_str(&text[from..i]);
        let a = i;
        while i < n {
            let c = text[i..].chars().next().unwrap();
            if !is_js_space(c) {
                break;
            }
            i += c.len_utf8();
        }
        if i == n {
            break;
        }
        // last line end of the run after its first character
        let mut keep = a;
        let mut k = i;
        while k > a {
            let c = text[..k].chars().next_back().unwrap();
            k -= c.len_utf8();
            if k <= a {
                break;
            }
            if is_line_end(c) {
                keep = k;
                break;
            }
        }
        out.push_str(&text[keep..i]);
    }
    out
}

fn acc_descr_value(image: &str) -> String {
    let mut j = image.find("accDescr").unwrap_or(0) + 8;
    let b = image.as_bytes();
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
        j += 1;
    }
    if b.get(j) == Some(&b':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(j, |p| j + p);
    let close = image.rfind('}').unwrap_or(image.len());
    let body = if close > open { &image[open + 1..close] } else { "" };
    let s = drop_line_ends(&drop_line_starts(body));
    let s = collapse_blanks(&s);
    // `[\n\r]{2,}` as one `\n`
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if c == '\n' || c == '\r' {
            if run == 0 {
                start = i;
            }
            run += 1;
        } else {
            if run > 0 {
                if run >= 2 { out.push('\n') } else { out.push_str(&s[start..i]) }
                run = 0;
            }
            out.push(c);
        }
    }
    if run > 0 {
        if run >= 2 { out.push('\n') } else { out.push_str(&s[start..]) }
    }
    out
}

const TAB_STOP: usize = 4;

fn expand_tabs(line: &str) -> Cow<'_, str> {
    if !line.contains('\t') {
        return Cow::Borrowed(line);
    }
    let mut out = String::new();
    let mut col = 0usize;
    for c in line.chars() {
        if c == '\t' {
            let k = TAB_STOP - (col % TAB_STOP);
            for _ in 0..k {
                out.push(' ');
            }
            col += k;
        } else {
            out.push(c);
            col += c.len_utf16();
        }
    }
    Cow::Owned(out)
}

/// a data token's text between its braces or quotes, without blank first and last lines,
/// trailing blanks and the indentation its lines share
fn data_text(image: &str) -> String {
    let inner = if image.starts_with('{') { &image[1..image.rfind('}').unwrap_or(1).max(1)] } else { &image[1..image.len().saturating_sub(1).max(1)] };
    let lines: Vec<Cow<str>> = inner.split('\n').map(expand_tabs).collect();
    let (mut first, mut last) = (0isize, lines.len() as isize - 1);
    while first <= last && js_trim(&lines[first as usize]).is_empty() {
        first += 1;
    }
    while last >= first && js_trim(&lines[last as usize]).is_empty() {
        last -= 1;
    }
    let mut indent = usize::MAX;
    for k in first..=last {
        let line: &str = &lines[k as usize];
        let body = js_trim_start(line);
        if !body.is_empty() {
            indent = indent.min(line.encode_utf16().count() - body.encode_utf16().count());
        }
    }
    let mut out: Vec<&str> = Vec::new();
    for k in first..=last {
        let line: &str = &lines[k as usize];
        // the indent is whitespace, all in the BMP: one char per code unit
        let skip = line.char_indices().nth(indent.min(line.chars().count())).map_or(line.len(), |(i, _)| i);
        out.push(js_trim_end(&line[skip..]));
    }
    out.join("\n")
}

fn kind_short(k: K) -> Option<&'static str> {
    Some(match k {
        K::Ui => "ui",
        K::Pcr | K::Processor => "pcr",
        K::Cmd | K::Command => "cmd",
        K::Rmo | K::Readmodel => "rmo",
        K::Evt | K::Event => "evt",
        _ => return None,
    })
}

fn is_data_type(k: K) -> bool {
    matches!(k, K::Json | K::Jsobj | K::Figma | K::Salt | K::Uri | K::Md | K::Html | K::Text)
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    toks: &'a [Tok],
    i: usize,
    doc: Document,
    frame_ids: HashSet<String>,
    relations: usize,
    limits: Limits,
    title: String,
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, toks: &'a [Tok], limits: &Limits) -> Self {
        Parser { text, toks, i: 0, doc: Document::default(), frame_ids: HashSet::new(), relations: 0, limits: *limits, title: String::new() }
    }

    fn k(&self) -> K {
        self.toks[self.i.min(self.toks.len() - 1)].k
    }

    fn raw(&self, i: usize) -> &'a str {
        let t = &self.toks[i];
        &self.text[t.s..t.e]
    }

    fn shown(&self, i: usize) -> Cow<'a, str> {
        display(self.raw(i))
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let t = self.toks[self.i.min(self.toks.len() - 1)];
        let got = if t.k == K::Eof { "the end of the text".to_string() } else { format!("`{}`", self.text[t.s..t.e].trim().chars().take(24).collect::<String>()) };
        Err(format!("Expected {want}, got {got}."))
    }

    fn expect(&mut self, k: K, want: &str) -> R<usize> {
        if self.k() != k {
            return self.fail(want);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn kind_of(&mut self) -> R<(String, &'static str)> {
        let Some(short) = kind_short(self.k()) else { return self.fail("a kind (`ui`, `pcr`, `cmd`, `rmo` or `evt`)") };
        let t = self.shown(self.i).into_owned();
        self.i += 1;
        Ok((t, short))
    }

    fn qualified_name(&mut self) -> R<String> {
        let j = self.expect(K::Id, "a name")?;
        let mut v = self.shown(j).into_owned();
        while self.k() == K::Dot {
            self.i += 1;
            let j = self.expect(K::Id, "a name")?;
            v.push('.');
            v.push_str(&self.shown(j));
        }
        Ok(v)
    }

    /// an optional data type between backticks, then a data token of `kind`
    fn data(&mut self, kind: K) -> R<Data> {
        let mut ty = None;
        if self.k() == K::Backtick {
            self.i += 1;
            if !is_data_type(self.k()) {
                return self.fail("a data type such as `json`");
            }
            ty = Some(self.shown(self.i).into_owned());
            self.i += 1;
            self.expect(K::Backtick, "`")?;
        }
        let j = self.expect(kind, "data")?;
        Ok(Data { text: data_text(&self.shown(j)), r#type: ty })
    }

    pub fn document(&mut self) -> R<()> {
        if self.k() != K::Header {
            return self.fail("`eventmodeling`");
        }
        self.i += 1;
        loop {
            match self.k() {
                K::Eof => return Ok(()),
                K::Tf | K::Timeframe | K::Rf | K::Resetframe => self.frame()?,
                K::Entity => {
                    self.i += 1;
                    let name = self.qualified_name()?;
                    self.doc.entities.push(Entity { name });
                }
                K::Data => {
                    self.i += 1;
                    let j = self.expect(K::Id, "a name")?;
                    let name = self.shown(j).into_owned();
                    let data = self.data(K::DataBlock)?;
                    self.doc.data_blocks.push(DataBlock { name, data });
                }
                K::Note => {
                    self.i += 1;
                    let j = self.expect(K::FrameId, "a frame id such as `01`")?;
                    let frame = self.shown(j).into_owned();
                    let data = self.data(K::DataBlock)?;
                    self.doc.notes.push(Note { frame, data });
                }
                K::Gwt => self.gwt()?,
                K::Title => {
                    // the last one wins, even an empty one
                    self.title = title_value(&self.shown(self.i));
                    self.i += 1;
                }
                K::AccTitle => {
                    let s = self.shown(self.i);
                    self.doc.acc_title = acc_title_value(&s);
                    self.i += 1;
                }
                K::AccDescr => {
                    let s = self.shown(self.i);
                    self.doc.acc_descr = acc_descr_value(&s);
                    self.i += 1;
                }
                _ => return self.fail("a statement such as `tf 01 evt Name`"),
            }
        }
    }
}

impl<'a> Parser<'a> {
    /// a frame keyword, its id, kind and qualified name, then its sources, a data reference and
    /// inline data, each optional
    fn frame(&mut self) -> R<()> {
        let reset = matches!(self.k(), K::Rf | K::Resetframe);
        self.i += 1;
        let j = self.expect(K::FrameId, "a frame id such as `01`")?;
        let id = self.shown(j).into_owned();
        if self.frame_ids.contains(&id) {
            return Err(format!("Duplicate event modeling frame ID \"{id}\""));
        }
        let (keyword, kind) = self.kind_of()?;
        let name = self.qualified_name()?;
        let mut sources = Vec::new();
        while self.k() == K::Arrow {
            self.i += 1;
            let j = self.expect(K::FrameId, "a frame id such as `01`")?;
            sources.push(self.shown(j).into_owned());
            self.relations += 1;
            if self.relations > self.limits.max_edges {
                return Err(format!("The diagram has {} relations, over the limit of {}.", self.relations, self.limits.max_edges));
            }
        }
        let mut data_ref = None;
        if self.k() == K::OpenRef {
            self.i += 1;
            let j = self.expect(K::Id, "a name")?;
            data_ref = Some(self.shown(j).into_owned());
            self.expect(K::CloseRef, "`]]`")?;
        }
        let data = if matches!(self.k(), K::Backtick | K::DataInline) { Some(self.data(K::DataInline)?) } else { None };
        self.frame_ids.insert(id.clone());
        self.doc.frames.push(Frame { id, reset, kind: kind.to_string(), keyword, name, sources, data_ref, data });
        if self.doc.frames.len() > self.limits.max_nodes {
            return Err(format!("The diagram has {} frames, over the limit of {}.", self.doc.frames.len(), self.limits.max_nodes));
        }
        Ok(())
    }

    fn steps(&mut self) -> R<Vec<GwtStep>> {
        let mut out = Vec::new();
        loop {
            let (keyword, kind) = self.kind_of()?;
            let j = self.expect(K::Id, "a name")?;
            out.push(GwtStep { kind: kind.to_string(), keyword, name: self.shown(j).into_owned() });
            if kind_short(self.k()).is_none() {
                return Ok(out);
            }
        }
    }

    fn gwt(&mut self) -> R<()> {
        self.i += 1;
        let j = self.expect(K::FrameId, "a frame id such as `01`")?;
        let frame = self.shown(j).into_owned();
        self.expect(K::Given, "`given`")?;
        let given = self.steps()?;
        let mut when = Vec::new();
        if self.k() == K::When {
            self.i += 1;
            when = self.steps()?;
        } else if self.k() != K::Then {
            return self.fail("`then`");
        }
        if self.k() != K::Then {
            return self.fail("`then`");
        }
        self.i += 1;
        let then = self.steps()?;
        self.doc.gwts.push(Gwt { frame, given, when, then });
        Ok(())
    }

    pub fn finish(mut self, front_matter_title: Option<String>) -> Document {
        let title = if !self.title.is_empty() { Some(std::mem::take(&mut self.title)) } else { front_matter_title.filter(|t| !t.is_empty()) };
        self.doc.title = title;
        self.doc
    }
}
