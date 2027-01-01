//! The treeView lexer: the token rules of Mermaid 12's Chevrotain lexer (built from
//! `treeView.langium`) in its order, first match wins, line breaks and `%%` comments kept as
//! tokens for the parser to skip. Before it runs, Mermaid's box-drawing pass rewrites pasted
//! `tree(1)` output (`├──`, `└──`, `│`, and the heavy `┣━━`, `┗━━`, `┃`) into indented lines.

use crate::shared::yaml::is_js_space;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum K {
    Header,
    AccDescr,
    AccTitle,
    Title,
    Class,
    Icon,
    Desc,
    Indent,
    Quoted,
    Bare,
    Comment,
    Newline,
    Error,
    Eof,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    pub kind: K,
    pub start: usize,
    pub end: usize,
}

pub(crate) const HEADER: &str = "treeView-beta";

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

const TAB_WIDTH: usize = 4;
const INDENT_UNIT: usize = 4;
const DEFAULT_WIDTH: usize = 4;

fn is_dash(c: char) -> bool {
    matches!(c, '\u{2500}' | '\u{2501}')
}
fn is_vertical(c: char) -> bool {
    matches!(c, '\u{2502}' | '\u{2503}')
}
fn is_branch(c: char) -> bool {
    matches!(c, '\u{2514}' | '\u{2517}' | '\u{251c}' | '\u{2523}')
}
fn is_glyph(c: char) -> bool {
    is_dash(c) || is_vertical(c) || is_branch(c)
}

/// blank, comment and metadata lines, which pass unchanged and are not content
fn passes(line: &str) -> bool {
    if js_trim(line).is_empty() {
        return true;
    }
    let t = line.trim_start_matches(is_js_space);
    if t.starts_with("%%") {
        return true;
    }
    if let Some(r) = t.strip_prefix("title") {
        return r.starts_with([' ', '\t']);
    }
    if let Some(r) = t.strip_prefix("accTitle") {
        return r.trim_start_matches([' ', '\t']).starts_with(':');
    }
    if let Some(r) = t.strip_prefix("accDescr") {
        let r = r.trim_start_matches([' ', '\t']);
        return r.starts_with(':') || r.starts_with('{');
    }
    false
}

/// `^[\s│┃]+$`
fn decoration(line: &str) -> bool {
    !line.is_empty() && line.chars().all(|c| is_js_space(c) || is_vertical(c))
}

/// 0: none, 1: some, 2: only glyphs and blanks
fn glyphs(line: &str) -> u8 {
    let (mut only, mut some) = (true, false);
    for c in line.chars() {
        if is_glyph(c) {
            some = true;
        } else if !is_js_space(c) {
            only = false;
        }
    }
    if !some { 0 } else if only { 2 } else { 1 }
}

/// the end (after the `;`) of the entity `#\w+;` at `i`
fn entity_at(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'#') {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
        j += 1;
    }
    (j > i + 1 && b.get(j) == Some(&b';')).then_some(j + 1)
}

/// the first branch glyph: its byte index and its column as Mermaid 12 counted it
fn branch_column(line: &str) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let mut col = 0;
    let mut j = 0;
    while j < line.len() {
        let c = line[j..].chars().next().unwrap();
        if is_branch(c) {
            return Some((j, col));
        }
        if c == '\t' {
            col += TAB_WIDTH;
            j += 1;
            continue;
        }
        if let Some(end) = entity_at(b, j) {
            let digits = b[j + 1..end - 1].iter().all(|c| c.is_ascii_digit());
            col += end - j + if digits { 3 } else { 2 };
            j = end;
            continue;
        }
        col += c.len_utf16();
        j += c.len_utf8();
    }
    None
}

/// what follows the branch glyph, its dashes and the spaces after them, tabs as four spaces
fn branch_content(line: &str, index: usize) -> Option<String> {
    let mut j = index + line[index..].chars().next().unwrap().len_utf8();
    while let Some(c) = line[j..].chars().next() {
        if is_dash(c) { j += c.len_utf8() } else { break }
    }
    while matches!(line.as_bytes().get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    let rest = line[j..].trim_end_matches(is_js_space);
    if rest.is_empty() {
        return None;
    }
    Some(rest.replace('\t', "    "))
}

fn segment_width(lines: &[&str]) -> usize {
    let (mut boxed, mut width) = (false, 0);
    for line in lines {
        if passes(line) || decoration(line) {
            continue;
        }
        if !boxed {
            boxed = glyphs(line) != 0;
        }
        if width == 0 {
            let col = branch_column(line).map_or(0, |b| b.1);
            if col > 0 {
                width = col;
            }
        }
        if boxed && width > 0 {
            break;
        }
    }
    if !boxed {
        0
    } else if width == 0 {
        DEFAULT_WIDTH
    } else {
        width
    }
}

/// Mermaid 12's box-drawing pass over the diagram text (without the appended line break).
/// `Ok(None)` when it does nothing, `Ok(Some(text))` for the rewrite, `Err` where it threw.
pub(crate) fn box_drawing(text: &str) -> Result<Option<String>, String> {
    if !text.chars().any(is_glyph) {
        return Ok(None);
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    lines.push("");
    let Some(header) = lines.iter().position(|l| js_trim(l) == HEADER || js_trim(l) == "treeView") else { return Ok(None) };
    let width = segment_width(&lines[header + 1..]);
    if width == 0 {
        return Ok(None);
    }
    let mut out: Vec<std::borrow::Cow<str>> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        if i <= header || passes(line) {
            out.push((*line).into());
            continue;
        }
        if decoration(line) {
            continue;
        }
        if let Some((index, col)) = branch_column(line) {
            let Some(content) = branch_content(line, index) else {
                return Err(format!("Line {}: Empty node: expected a name after the box-drawing prefix", i + 1));
            };
            let depth = ((col as f64 / width as f64).round() as usize) + 1;
            let mut s = " ".repeat(INDENT_UNIT * depth);
            s.push_str(&content);
            out.push(s.into());
            continue;
        }
        let kind = glyphs(line);
        if kind == 2 {
            continue;
        }
        if kind == 0 && line.chars().next().is_some_and(is_js_space) {
            return Err(format!("Line {}: Unexpected indentation without box-drawing characters", i + 1));
        }
        out.push((*line).into());
    }
    Ok(Some(out.join("\n")))
}

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}
fn is_break(b: u8) -> bool {
    b == b'\n' || b == b'\r'
}
fn name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}
fn name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

struct Lexer<'a> {
    s: &'a str,
    b: &'a [u8],
    /// length without the appended line break
    len: usize,
    kind: K,
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> u8 {
        self.b.get(i).copied().unwrap_or(0)
    }
    fn blanks(&self, mut q: usize) -> usize {
        while q < self.b.len() && is_blank(self.b[q]) {
            q += 1;
        }
        q
    }
    fn spaces(&self, mut q: usize) -> usize {
        while q < self.s.len() {
            let Some(c) = self.s[q..].chars().next() else { break };
            if is_js_space(c) { q += c.len_utf8() } else { break }
        }
        q
    }
    fn name_chars(&self, mut q: usize) -> usize {
        while q < self.b.len() && name_char(self.b[q]) {
            q += 1;
        }
        q
    }
    fn line_end(&self, mut q: usize) -> usize {
        while q < self.b.len() && !is_break(self.b[q]) {
            q += 1;
        }
        q
    }
    /// `[^\n\r]*?(?=%%)|[^\n\r]*`
    fn line_tail(&self, mut q: usize) -> usize {
        while q < self.b.len() {
            let c = self.b[q];
            if is_break(c) || (c == b'%' && self.at(q + 1) == b'%') {
                break;
            }
            q += 1;
        }
        q
    }
    fn m(&mut self, kind: K, end: usize) -> Option<usize> {
        self.kind = kind;
        Some(end)
    }

    fn annotation_at(&self, k: usize, run: bool) -> bool {
        let c = self.at(k);
        if c == b':' && self.s[k..].starts_with(":::") {
            return !run || name_start(self.at(self.blanks(k + 3)));
        }
        if c == b'#' {
            return self.at(k + 1) == b'#';
        }
        self.s[k..].starts_with("icon(")
    }

    fn bare_name(&self, p: usize) -> usize {
        let c = self.at(p);
        if p >= self.len || is_blank(c) || is_break(c) || c == b'"' || c == b'\'' {
            return p;
        }
        if self.annotation_at(p, false) {
            return p;
        }
        let mut j = p + self.s[p..].chars().next().map_or(1, |c| c.len_utf8());
        let n = self.b.len();
        while j < n {
            let d = self.b[j];
            if is_break(d) {
                break;
            }
            if is_blank(d) {
                let k = self.blanks(j);
                if self.annotation_at(k, true) {
                    break;
                }
                j = k;
                continue;
            }
            j += 1;
        }
        j
    }

    fn accessibility_at(&mut self, q: usize) -> Option<usize> {
        let t = &self.s[q..];
        if t.starts_with("accDescr") {
            let r = q + 8;
            let colon = self.blanks(r);
            if self.at(colon) == b':' {
                let e = self.line_tail(colon + 1);
                return self.m(K::AccDescr, e);
            }
            let b = self.spaces(r);
            if self.at(b) == b'{' {
                if let Some(c) = self.s[b + 1..].find('}') {
                    return self.m(K::AccDescr, b + 1 + c + 1);
                }
            }
        }
        if t.starts_with("accTitle") {
            let r = self.blanks(q + 8);
            if self.at(r) == b':' {
                let e = self.line_tail(r + 1);
                return self.m(K::AccTitle, e);
            }
        }
        if t.starts_with("title") {
            let r = q + 5;
            let e = if is_blank(self.at(r)) { self.line_tail(r + 1) } else { r };
            return self.m(K::Title, e);
        }
        None
    }

    fn annotation(&mut self, q: usize) -> Option<usize> {
        let c = self.at(q);
        if c == b':' && self.s[q..].starts_with(":::") {
            let r = self.blanks(q + 3);
            if !name_start(self.at(r)) {
                return None;
            }
            let e = self.name_chars(r + 1);
            return self.m(K::Class, e);
        }
        if self.s[q..].starts_with("icon(") {
            let mut r = self.name_chars(q + 5);
            if self.at(r) == b':' {
                let s2 = self.name_chars(r + 1);
                if s2 > r + 1 {
                    r = s2;
                }
            }
            return if self.at(r) == b')' { self.m(K::Icon, r + 1) } else { None };
        }
        if c == b'#' && self.at(q + 1) == b'#' {
            let e = self.line_end(q + 2);
            return self.m(K::Desc, e);
        }
        None
    }

    fn scan(&mut self, p: usize) -> Option<usize> {
        let c = self.at(p);
        let header = if self.s[p..].starts_with(HEADER) {
            Some(HEADER)
        } else {
            (self.s[p..].starts_with("treeView") && crate::shared::prep::at_diagram_start(self.s, p)).then_some("treeView")
        };
        if let Some(header) = header {
            let e = p + header.len();
            let d = self.s[e..].chars().next();
            if d.is_none_or(is_js_space) || (d == Some('%') && self.at(e + 1) == b'%') {
                let bare = self.bare_name(p);
                return if bare > e { self.m(K::Bare, bare) } else { self.m(K::Header, e) };
            }
        }
        let blank = is_blank(c);
        let q = if blank { self.blanks(p) } else { p };
        let mut e = self.accessibility_at(q);
        if e.is_none() && blank {
            e = self.annotation(q);
        }
        if e.is_none() && blank {
            e = self.m(K::Indent, q);
        }
        if e.is_none() && (c == b'"' || c == b'\'') {
            if let Some(close) = self.s[p + 1..].find(c as char) {
                e = self.m(K::Quoted, p + 1 + close + 1);
            }
        }
        if e.is_none() && c == b'%' && self.at(p + 1) == b'%' {
            let le = self.line_end(p + 2);
            e = self.m(K::Comment, le);
        }
        if e.is_none() && is_break(c) {
            let n = if c == b'\r' && self.at(p + 1) == b'\n' { 2 } else { 1 };
            e = self.m(K::Newline, p + n);
        }
        if e.is_none() {
            let bare = self.bare_name(p);
            if bare > p {
                e = self.m(K::Bare, bare);
            }
        }
        e
    }
}

/// Lex the text (which ends in a line break). The tokens end with `Eof`.
pub(crate) fn lex(text: &str) -> Vec<Tok> {
    let mut lx = Lexer { s: text, b: text.as_bytes(), len: text.len().saturating_sub(1), kind: K::Error };
    let mut toks = Vec::with_capacity(text.len() / 4 + 8);
    let n = text.len();
    let mut p = 0;
    let mut error: Option<usize> = None;
    while p < n {
        match lx.scan(p) {
            None => {
                error.get_or_insert(p);
                p += text[p..].chars().next().map_or(1, |c| c.len_utf8());
            }
            Some(end) => {
                if let Some(s) = error.take() {
                    toks.push(Tok { kind: K::Error, start: s, end: p });
                }
                toks.push(Tok { kind: lx.kind, start: p, end });
                p = end;
            }
        }
    }
    if let Some(s) = error {
        toks.push(Tok { kind: K::Error, start: s, end: n });
    }
    toks.push(Tok { kind: K::Eof, start: n, end: n });
    toks
}
