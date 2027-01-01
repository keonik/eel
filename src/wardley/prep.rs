//! What Mermaid does to a wardley map's text before its lexer sees it. The helpers and the front
//! matter are `crate::shared::prep`'s. Unlike the shared pipeline this one records each rewrite
//! as an edit (`Buf`, `Edits`) so the lexer's offsets can be mapped back to the source
//! (`Prepared::source`: wardley's errors carry Mermaid's code and a source offset), and its
//! detector is Mermaid 12's.

use std::borrow::Cow;

use crate::shared::prep::{cut_line_comments, front_matter_at as front_matter, FrontMatterError, char_at, spaces, tag_quotes, directive_end, style_semicolon};

pub(crate) struct Prepared {
    /// the text to lex, with the appended line break
    pub text: String,
    /// the front matter's `title`
    pub title: Option<String>,
    /// piecewise-linear map from offsets in `text` to offsets in the source: `(text, source)`
    /// breakpoints in order; the appended line break is at the end of the source
    map: Vec<(usize, usize)>,
    /// length of `text` without the appended line break
    len: usize,
    /// where the text after the front matter starts in the source
    pub body_start: usize,
    src_len: usize,
}

impl Prepared {
    /// the source offset of the byte at `i` of `text`
    pub fn source(&self, i: usize) -> usize {
        if i >= self.len {
            return self.src_len;
        }
        let k = self.map.partition_point(|&(t, _)| t <= i);
        let (t, s) = self.map[k.saturating_sub(1)];
        s + (i - t)
    }
}


// the rewrites, each as a list of edits so that the offsets can be mapped back to the source

struct Buf {
    text: String,
    map: Vec<(usize, usize)>,
}

impl Buf {
    fn src_at(&self, i: usize) -> usize {
        let k = self.map.partition_point(|&(t, _)| t <= i);
        let (t, s) = self.map[k.saturating_sub(1)];
        s + (i - t)
    }

    /// apply `edits` (sorted, not overlapping): delete `[a, b)` or replace it with a string
    fn apply(&mut self, edits: &[(usize, usize, Cow<'static, str>)]) {
        if edits.is_empty() {
            return;
        }
        let mut out = String::with_capacity(self.text.len());
        let mut map = Vec::with_capacity(self.map.len() + edits.len() * 2);
        let mut at = 0usize;
        let push_kept = |out: &mut String, map: &mut Vec<(usize, usize)>, this: &Buf, a: usize, b: usize| {
            if a >= b {
                return;
            }
            let n = out.len();
            map.push((n, this.src_at(a)));
            let k = this.map.partition_point(|&(t, _)| t <= a);
            for &(t, s) in &this.map[k..] {
                if t >= b {
                    break;
                }
                map.push((n + t - a, s));
            }
            out.push_str(&this.text[a..b]);
        };
        for (a, b, r) in edits {
            push_kept(&mut out, &mut map, self, at, *a);
            if !r.is_empty() {
                map.push((out.len(), self.src_at(*a)));
                out.push_str(r);
            }
            at = *b;
        }
        let end = self.text.len();
        push_kept(&mut out, &mut map, self, at, end);
        if map.is_empty() {
            map.push((0, self.src_at(0)));
        }
        self.text = out;
        self.map = map;
    }
}

type Edits = Vec<(usize, usize, Cow<'static, str>)>;

fn crlf_edits(text: &str) -> Edits {
    let b = text.as_bytes();
    let mut e = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        if c == b'\r' {
            if b.get(i + 1) == Some(&b'\n') {
                e.push((i, i + 1, Cow::Borrowed("")));
            } else {
                e.push((i, i + 1, Cow::Borrowed("\n")));
            }
        }
    }
    e
}

fn directive_edits(text: &str) -> Edits {
    let mut e = Vec::new();
    if !text.contains("%%{") {
        return e;
    }
    let mut i = 0;
    while let Some(p) = text[i..].find("%%{") {
        let at = i + p;
        match directive_end(text, at) {
            None => i = at + 3,
            Some(end) => {
                e.push((at, end.min(text.len()), Cow::Borrowed("")));
                i = end.min(text.len());
            }
        }
    }
    e
}

/// `^\s*%%(?!{)[^\n]+\n?` on every line, removed
fn comment_edits(text: &str) -> Edits {
    let mut e = Vec::new();
    if !text.contains("%%") {
        return e;
    }
    let b = text.as_bytes();
    let mut i = 0; // start of a line
    loop {
        let j = spaces(text, i);
        if b.get(j) == Some(&b'%') && b.get(j + 1) == Some(&b'%') && b.get(j + 2) != Some(&b'{') {
            let k = b[j + 2..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| j + 2 + p);
            if k > j + 2 {
                let done = if k < b.len() { k + 1 } else { k };
                e.push((i, done, Cow::Borrowed("")));
                i = done;
                if i >= b.len() {
                    break;
                }
                continue;
            }
        }
        match text[j.max(i)..].find(['\n', '\r', '\u{2028}', '\u{2029}']) {
            Some(p) => {
                let at = j.max(i) + p;
                i = at + char_at(text, at).unwrap().len_utf8();
            }
            None => break,
        }
    }
    e
}

fn style_edits(text: &str) -> Edits {
    let mut e = Vec::new();
    if !text.contains(';') || !(text.contains("style") || text.contains("classDef")) {
        return e;
    }
    let mut ls = 0;
    loop {
        let le = text[ls..].find(['\n', '\r', '\u{2028}', '\u{2029}']).map_or(text.len(), |p| ls + p);
        let line = &text[ls..le];
        if line.contains(';') && (line.contains("style") || line.contains("classDef")) {
            let chars: Vec<char> = line.chars().collect();
            let mut drops: Vec<usize> = Vec::new();
            // both words are tried on the line as it was after the first drop
            let mut cur = chars.clone();
            let mut idx: Vec<usize> = (0..chars.len()).collect();
            for word in ["style", "classDef"] {
                if let Some(m) = style_semicolon(&cur, word) {
                    drops.push(idx[m]);
                    cur.remove(m);
                    idx.remove(m);
                }
            }
            drops.sort_unstable();
            for d in drops {
                let off: usize = chars[..d].iter().map(|c| c.len_utf8()).sum();
                e.push((ls + off, ls + off + chars[d].len_utf8(), Cow::Borrowed("")));
            }
        }
        if le >= text.len() {
            break;
        }
        ls = le + char_at(text, le).unwrap().len_utf8();
    }
    e
}

pub(crate) fn prepare(src: &str) -> Result<Prepared, FrontMatterError> {
    let (body_start, title, _fm, _fence) = front_matter(src)?;
    let body = &src[body_start..];
    let mut buf = Buf { text: body.to_string(), map: vec![(0, body_start)] };
    // 1. CRLF and CR read as LF; `="x"` inside a tag becomes `='x'`
    if body.contains('\r') {
        let e = crlf_edits(&buf.text);
        buf.apply(&e);
    }
    if let Cow::Owned(t) = tag_quotes(&buf.text) {
        buf.text = t;
    }
    // 2. directives, then whole-line comments
    let e = directive_edits(&buf.text);
    buf.apply(&e);
    let e = comment_edits(&buf.text);
    buf.apply(&e);
    // 3. `style …:…#…;` loses its last `;`, then entities become placeholders
    let e = style_edits(&buf.text);
    buf.apply(&e);
    // 4. leading blanks trimmed, a line break appended
    let lead = spaces(&buf.text, 0);
    if lead > 0 {
        buf.apply(&[(0, lead, Cow::Borrowed(""))]);
    }
    let len = buf.text.len();
    buf.text.push('\n');
    Ok(Prepared { text: buf.text, title, map: buf.map, len, body_start, src_len: src.len() })
}

/// Whether Mermaid's detector sees a Wardley map: v12's `detectType` took the text after the
/// front matter, removed directives (`%%{name…}%%`) and then every `\s*%%.*\n`, and tested
/// `/^\s*wardley-beta/i`.
pub(crate) fn detects(src: &str, body_start: usize) -> bool {
    let body = &src[body_start..];
    let mut buf = Buf { text: body.to_string(), map: vec![(0, 0)] };
    if body.contains('\r') {
        let e = crlf_edits(&buf.text);
        buf.apply(&e);
    }
    let e = directive_edits(&buf.text);
    buf.apply(&e);
    let t = &buf.text;
    if !t.contains("%%") {
        return starts_wardley(t);
    }
    starts_wardley(&cut_line_comments(t))
}

fn starts_wardley(t: &str) -> bool {
    let i = spaces(t, 0);
    let header = t[i..].chars().take(13).collect::<String>().to_ascii_lowercase();
    header.starts_with("wardley-beta") || crate::diagrams::word(&header, "wardley")
}
