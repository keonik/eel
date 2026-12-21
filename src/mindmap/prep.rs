//! What Mermaid does to a mindmap's text before its lexer sees it. The steps and the helpers are
//! `crate::shared::prep`'s; this front end keeps its own pipeline for two reasons the shared one
//! cannot serve: the lexer's markdown test needs to know where a removed directive or dropped `;`
//! sat right after a `"``, so the cuts leave a private-use [`HOLE`] character to be found and
//! stripped again (shared `drop_style_semicolons_marked` takes it as a parameter), and directives
//! and comment lines are cut in one pass (`holes`: Mermaid 13's `source-view`, with look-ahead
//! helpers that remember where they were), which reads a directive inside or beside a comment
//! line, as in `%%%{x}%%`, differently from the shared pipeline's two separate passes.
//! Treeview and treemap read their text through it too.

use std::borrow::Cow;

use crate::shared::yaml::is_js_space;
use crate::shared::prep::{drop_style_semicolons_marked, front_matter, char_at, spaces, word_end, tag_quotes, directive_end, step, entities_to_placeholders};

/// a private-use character standing for a removed span right after `"``, so that the lexer's
/// markdown test can tell a gap there from none (see [`Prepared::holes`])
const HOLE: char = '\u{F8FD}';

pub(crate) struct Prepared {
    /// where the diagram keyword is in the source: after the front matter, directives, `%%`
    /// comment lines and blanks (Mermaid's `diagramStart`, on the text as written)
    pub start: usize,
    /// the same on the body with its directives cut out (a keyword may be split by one)
    pub cut_start: Option<usize>,
    pub cut_body: String,
    /// where a removed directive or dropped `;` sat right after a `"`` (only with `prepare_marked`)
    pub holes: Vec<usize>,
    /// the text to lex, with the appended line break
    pub text: String,
    /// the front matter's `title`
    pub title: Option<String>,
}

// removed spans: a port of Mermaid 13's `source-view` (`holes`, `commentAt`, `cut`). It reads the
// directives, then the `%%` comment lines "as in the text with the directives cut out", with
// helpers that remember where they were (so a line checked after a look-ahead can see a
// directive differently than one checked alone); ported as written, quirks included.

#[derive(Clone, Copy)]
struct Hole {
    start: usize,
    end: usize,
    directive: bool,
}

/// the directives of `text`, as Mermaid's directive scan finds them: from `%%{`, ending at the
/// first `}%%` (see [`directive_end`]), the next search starting at the end of the last one
fn scan_directives(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = text[i..].find("%%{") {
        let at = i + p;
        match directive_end(text, at) {
            Some(end) => {
                out.push((at, end));
                i = end.max(at + 3);
            }
            None => i = at + 3,
        }
    }
    out
}

/// `lineEnds`: the first of `chars` at or after `q`, found with a cached search per character
struct LineEnds {
    chars: &'static [u8],
    next: Vec<i64>,
}

impl LineEnds {
    fn new(chars: &'static [u8], ucode: bool) -> Self {
        LineEnds { chars, next: vec![-2; chars.len() + if ucode { 2 } else { 0 }] }
    }

    fn find(&mut self, text: &str, q: usize) -> usize {
        let mut min = text.len();
        let n = self.next.len();
        for k in 0..n {
            let mut at = self.next[k];
            if at != -1 && at < q as i64 {
                let from = q.min(text.len());
                let found = if k < self.chars.len() {
                    text[from..].find(self.chars[k] as char)
                } else {
                    text[from..].find(if k == self.chars.len() { '\u{2028}' } else { '\u{2029}' })
                };
                at = found.map_or(-1, |p| (from + p) as i64);
                self.next[k] = at;
            }
            if at != -1 && (at as usize) < min {
                min = at as usize;
            }
        }
        min
    }
}

/// `outsideDirectives`: line ends found outside the directives
struct Outside {
    d: usize,
}

impl Outside {
    fn find(&mut self, text: &str, le: &mut LineEnds, dirs: &[(usize, usize)], mut q: usize) -> usize {
        if dirs.is_empty() {
            return le.find(text, q);
        }
        loop {
            let e = le.find(text, q);
            while self.d < dirs.len() && dirs[self.d].1 <= e {
                self.d += 1;
            }
            match dirs.get(self.d) {
                Some(r) if r.0 <= e => q = r.1,
                _ => return e,
            }
        }
    }
}

struct Holes<'a> {
    text: &'a str,
    dirs: &'a [(usize, usize)],
    d: usize,
}

impl Holes<'_> {
    /// the directive that starts at `i`, looking forward only
    fn dir_at(&mut self, i: usize) -> Option<(usize, usize)> {
        while self.d < self.dirs.len() && self.dirs[self.d].1 <= i {
            self.d += 1;
        }
        self.dirs.get(self.d).filter(|r| r.0 == i).copied()
    }

    /// `i`, or the first offset after the directives that start there
    fn past(&mut self, mut i: usize) -> usize {
        while let Some(r) = self.dir_at(i) {
            i = r.1;
        }
        i
    }

    fn ch(&self, i: usize) -> Option<char> {
        self.text.get(i..).and_then(|r| r.chars().next())
    }

    /// the offset of the first character after `%%` on the line starting at `q` (skipping blanks
    /// and directives), or none when the line is no comment
    fn comment_at(&mut self, q: usize) -> Option<usize> {
        let mut q = self.past(q);
        while let Some(c) = self.ch(q) {
            if !is_js_space(c) {
                break;
            }
            q = self.past(q + c.len_utf8());
        }
        if self.ch(q) != Some('%') {
            return None;
        }
        let second = self.past(q + 1);
        if self.ch(second) != Some('%') {
            return None;
        }
        let third = self.past(second + 1);
        match self.ch(third) {
            Some(c) if c != '{' && c != '\n' && c != '\r' => Some(third),
            _ => None,
        }
    }
}

/// Mermaid's `diagramStart` in the body: past blanks and `%%` comment lines (a `%%{` that is a
/// directive stays: those are skipped by the caller's loop over the directives)
fn diagram_start(body: &str) -> usize {
    let dirs = scan_directives(body);
    let skip_trivia = |from: usize| -> usize {
        let mut i = from;
        loop {
            while let Some(c) = char_at(body, i) {
                if !is_js_space(c) {
                    break;
                }
                i += c.len_utf8();
            }
            let at_dir = body.as_bytes().get(i + 2) == Some(&b'{') && dirs.iter().any(|d| d.0 == i);
            if !body[i.min(body.len())..].starts_with("%%") || at_dir {
                return i;
            }
            match body[i..].find('\n') {
                Some(p) => i += p,
                None => return body.len(),
            }
        }
    };
    let mut i = skip_trivia(0);
    for &(s, e) in &dirs {
        if e <= i {
            continue;
        }
        if s > i {
            break;
        }
        i = skip_trivia(e);
    }
    i
}

fn skip_cr_lf(text: &str, e: usize, min: usize) -> usize {
    let b = text.as_bytes();
    let mut n = e;
    if b.get(n) == Some(&b'\r') {
        n += 1;
    }
    if b.get(n) == Some(&b'\n') {
        n += 1;
    }
    if n == e { e + if min > 0 { char_at(text, e).map_or(1, |c| c.len_utf8()) } else { 0 } } else { n }
}

/// the directive spans and the comment lines Mermaid removes, sorted by start (they may overlap)
fn holes(text: &str) -> Vec<Hole> {
    let dirs = scan_directives(text);
    if dirs.is_empty() && !text.contains("%%") {
        return Vec::new();
    }
    let mut out: Vec<Hole> = Vec::new();
    let mut h = Holes { text, dirs: &dirs, d: 0 };
    let mut le = LineEnds::new(b"\n\r", false);
    let mut nl = LineEnds::new(b"\n\r", true);
    let (mut od_le, mut od_nl) = (Outside { d: 0 }, Outside { d: 0 });
    let mut ls = 0;
    while ls < text.len() {
        if let Some(third) = h.comment_at(ls) {
            let e = skip_cr_lf(text, od_le.find(text, &mut le, &dirs, third), 0);
            out.push(Hole { start: ls, end: e, directive: false });
            ls = e;
            continue;
        }
        let e = od_nl.find(text, &mut nl, &dirs, ls);
        if e >= text.len() {
            break;
        }
        ls = skip_cr_lf(text, e, 1);
    }
    if dirs.is_empty() {
        return out;
    }
    // the directives no comment swallowed, merged into the comments in source order
    let mut all: Vec<Hole> = Vec::with_capacity(out.len() + dirs.len());
    let mut k = 0;
    for &(rs, re) in &dirs {
        while k < out.len() && out[k].end <= rs {
            all.push(out[k]);
            k += 1;
        }
        if let Some(c) = out.get(k) {
            if c.start <= rs && re <= c.end {
                continue;
            }
            if c.start <= rs {
                all.push(*c);
                k += 1;
            }
        }
        all.push(Hole { start: rs, end: re, directive: true });
    }
    all.extend_from_slice(&out[k..]);
    all
}

/// `text` without the removed spans; with `mark`, a [`HOLE`] stands where a removed directive
/// sits right in or after a `"``
fn cut(text: &str, removed: &[Hole], mark: bool) -> String {
    if removed.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for h in removed {
        if h.start > at {
            out.push_str(&text[at..h.start]);
        }
        if h.end > at {
            if mark && h.directive {
                let before = out.trim_end_matches(HOLE);
                if before.ends_with("\"`") || (before.ends_with('"') && text[h.end.min(text.len())..].starts_with('`')) {
                    out.push(HOLE);
                }
            }
            at = h.end;
        }
    }
    out.push_str(&text[at.min(text.len())..]);
    out
}

#[allow(dead_code)]
pub(crate) fn prepare(src: &str, semis: bool) -> Result<Prepared, String> {
    prepare_inner(src, semis, false)
}

/// [`prepare`], with [`Prepared::holes`] filled in
pub(crate) fn prepare_marked(src: &str, semis: bool) -> Result<Prepared, String> {
    prepare_inner(src, semis, !src.contains(HOLE))
}

fn prepare_inner(src: &str, semis: bool, mark: bool) -> Result<Prepared, String> {
    let (body_start, title, _fm, _fence) = front_matter(src)?;
    let body = &src[body_start..];
    // 1. CRLF and CR read as LF; `="x"` inside a tag becomes `='x'`
    let mut text: Cow<str> = if body.contains('\r') { Cow::Owned(body.replace("\r\n", "\n").replace('\r', "\n")) } else { Cow::Borrowed(body) };
    text = step(text, tag_quotes);
    // 2. directives, then whole-line comments
    text = step(text, |t| {
        let h = holes(t);
        if h.is_empty() { Cow::Borrowed(t) } else { Cow::Owned(cut(t, &h, mark)) }
    });
    // 3. `style …:…#…;` loses its last `;`, then entities become placeholders
    if semis {
        text = step(text, |t| drop_style_semicolons_marked(t, mark.then_some(HOLE)));
    }
    text = step(text, entities_to_placeholders);
    // 4. leading blanks trimmed, a line break appended
    let lead = spaces(&text, 0);
    let mut s = String::with_capacity(text.len() - lead + 1);
    s.push_str(&text[lead..]);
    s.push('\n');
    let mut holes = Vec::new();
    if mark && s.contains(HOLE) {
        let mut clean = String::with_capacity(s.len());
        for c in s.chars() {
            if c == HOLE {
                holes.push(clean.len());
            } else {
                clean.push(c);
            }
        }
        s = clean;
    }
    let (cut_body, cut_start) = {
        let dirs = scan_directives(body);
        if dirs.is_empty() {
            (String::new(), None)
        } else {
            let hs: Vec<Hole> = dirs.iter().map(|&(a, b)| Hole { start: a, end: b, directive: true }).collect();
            let t = cut(body, &hs, false);
            let st = diagram_start(&t);
            (t, Some(st))
        }
    };
    Ok(Prepared { text: s, title, holes, start: body_start + diagram_start(body), cut_start, cut_body })
}


/// every Mermaid config the diagram carries, in the order Mermaid applies them: the front
/// matter's `config`, then each `init` directive (above the front matter and in the body).
/// Directives are the non-overlapping matches Mermaid's directive pattern finds, in order.
pub(crate) fn configs(src: &str) -> Vec<serde_json::Value> {
    let Ok((body_start, _, fm, fence_start)) = front_matter(src) else { return Vec::new() };
    let mut out: Vec<serde_json::Value> = fm.as_ref().and_then(|v| v.get("config")).cloned().into_iter().collect();
    if !src.contains("%%{") {
        return out;
    }
    for region in [&src[..fence_start], &src[body_start..]] {
        let mut i = 0;
        while let Some(p) = region[i..].find("%%{") {
            let at = i + p;
            let Some(end) = directive_end(region, at) else {
                i = at + 3;
                continue;
            };
            i = end.max(at + 3);
            let name_start = spaces(region, at + 3);
            let name_end = word_end(region, name_start);
            if !matches!(&region[name_start..name_end], "init" | "initialize") {
                continue;
            }
            let mut a = spaces(region, name_end);
            if region.as_bytes().get(a) == Some(&b':') {
                a = spaces(region, a + 1);
            }
            // an unclosed directive takes what Mermaid's pattern took (see `directive_end`)
            let close = region[at + 3..].find("}%%").map_or(end, |c| c + at + 3);
            if close <= a {
                continue;
            }
            if let Some(v) = super::json::read(region[a..close].trim_matches(is_js_space)) {
                out.push(v);
            }
        }
    }
    out
}
