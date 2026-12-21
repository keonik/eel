//! What Mermaid does to a railroad diagram's text before its lexer sees it. The helpers and the
//! front matter are `crate::shared::prep`'s. Unlike the shared pipeline this one records each
//! rewrite as an edit (`Edit`) so the lexer's offsets can be mapped back to the source (railroad's
//! diagnostics point into it), and its entity placeholders are the private-use `U+FDD1`/`U+FDD2`
//! pair its value reader looks for, not the `ﬂ°`/`¶ß` pair of `crate::shared::entities`.

use crate::shared::prep::{front_matter, char_at, is_word_b, spaces, word_end, directive_end, style_semicolon};

/// One rewrite of the text: the bytes `s..e` become `r`.
struct Edit {
    s: usize,
    e: usize,
    r: std::borrow::Cow<'static, str>,
}

pub(crate) struct Prepared {
    /// the text to lex, with the appended line break
    pub text: String,
    /// the front matter's `title`
    pub title: Option<String>,
    /// piecewise map from offsets in `text` to offsets in the source: (text offset, source offset)
    runs: Vec<(u32, u32)>,
    /// where the diagram text starts in the source, after the front matter
    pub body_start: usize,
}

impl Prepared {
    /// the source offset of the byte at `at` in the prepared text (the source's end past the text)
    pub fn source(&self, at: usize) -> usize {
        let i = self.runs.partition_point(|r| r.0 as usize <= at);
        match i.checked_sub(1) {
            Some(i) => self.runs[i].1 as usize + (at - self.runs[i].0 as usize),
            None => at,
        }
    }
}

// the rewrites, each as a list of edits to the text it is given

const PH_OPEN: &str = "\u{FDD1}";
const PH_CLOSE: &str = "\u{FDD2}";

fn tag_quote_edits(text: &str) -> Vec<Edit> {
    let mut out = vec![];
    if !text.contains('<') || !text.contains("=\"") {
        return out;
    }
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(p) = text[i..].find('<') {
        let lt = i + p;
        i = lt + 1;
        if !b.get(lt + 1).copied().is_some_and(is_word_b) {
            continue;
        }
        let j = word_end(text, lt + 1);
        let Some(close) = text[j..].find('>') else { break };
        let gt = j + close;
        let attrs = &text[j..gt];
        if attrs.contains("=\"") {
            let ab = attrs.as_bytes();
            let mut k = 0;
            while k < ab.len() {
                if ab[k] == b'=' && ab.get(k + 1) == Some(&b'"') {
                    if let Some(q) = attrs[k + 2..].find('"') {
                        out.push(Edit { s: j + k + 1, e: j + k + 2, r: "'".into() });
                        out.push(Edit { s: j + k + 2 + q, e: j + k + 3 + q, r: "'".into() });
                        k += q + 3;
                        continue;
                    }
                }
                k += char_at(attrs, k).unwrap().len_utf8();
            }
        }
        i = gt + 1;
    }
    out
}

fn directive_edits(text: &str) -> Vec<Edit> {
    let mut out = vec![];
    if !text.contains("%%{") {
        return out;
    }
    let mut i = 0;
    while let Some(p) = text[i..].find("%%{") {
        let at = i + p;
        match directive_end(text, at) {
            None => i = at + 3,
            Some(end) => {
                out.push(Edit { s: at, e: end.min(text.len()), r: "".into() });
                i = end;
            }
        }
        if i >= text.len() {
            break;
        }
    }
    out
}

/// `^\s*%%(?!{)[^\n]+\n?` on every line, removed
fn comment_edits(text: &str) -> Vec<Edit> {
    let mut out = vec![];
    if !text.contains("%%") {
        return out;
    }
    let b = text.as_bytes();
    let mut i = 0;
    loop {
        let j = spaces(text, i);
        if b.get(j) == Some(&b'%') && b.get(j + 1) == Some(&b'%') && b.get(j + 2) != Some(&b'{') {
            let k = b[j + 2..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| j + 2 + p);
            if k > j + 2 {
                let done = if k < b.len() { k + 1 } else { k };
                out.push(Edit { s: i, e: done, r: "".into() });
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
    out
}

/// on a line with `style…:<non-blanks>#…;` (and then `classDef…`), the last `;` goes
fn style_edits(text: &str) -> Vec<Edit> {
    let mut out = vec![];
    if !text.contains(';') || !(text.contains("style") || text.contains("classDef")) {
        return out;
    }
    let mut ls = 0;
    loop {
        let le = text[ls..].find(['\n', '\r', '\u{2028}', '\u{2029}']).map_or(text.len(), |p| ls + p);
        let line = &text[ls..le];
        if line.contains(';') && (line.contains("style") || line.contains("classDef")) {
            // each char with its byte offset in the text; a removed char leaves the list
            let mut chars: Vec<(char, usize)> = line.char_indices().map(|(o, c)| (c, ls + o)).collect();
            for word in ["style", "classDef"] {
                let cs: Vec<char> = chars.iter().map(|c| c.0).collect();
                if let Some(m) = style_semicolon(&cs, word) {
                    let (c, at) = chars.remove(m);
                    out.push(Edit { s: at, e: at + c.len_utf8(), r: "".into() });
                }
            }
        }
        if le >= text.len() {
            break;
        }
        ls = le + char_at(text, le).unwrap().len_utf8();
    }
    out
}

/// `#name;` is lexed as a placeholder no token rule takes: U+FDD1, the name, U+FDD2
fn entity_edits(text: &str) -> Vec<Edit> {
    let mut out = vec![];
    if !text.contains('#') {
        return out;
    }
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(p) = b[i..].iter().position(|&c| c == b'#') {
        let at = i + p;
        let j = word_end(text, at + 1);
        if j > at + 1 && b.get(j) == Some(&b';') {
            out.push(Edit { s: at, e: j + 1, r: format!("{PH_OPEN}{}{PH_CLOSE}", &text[at + 1..j]).into() });
            i = j + 1;
        } else {
            i = at + 1;
        }
    }
    out
}

/// Apply sorted, non-overlapping edits to `text`, carrying the offset map along.
fn apply(text: String, runs: Vec<(u32, u32)>, edits: Vec<Edit>) -> (String, Vec<(u32, u32)>) {
    if edits.is_empty() {
        return (text, runs);
    }
    let map = |at: usize| -> u32 {
        let i = runs.partition_point(|r| r.0 as usize <= at);
        match i.checked_sub(1) {
            Some(i) => runs[i].1 + (at - runs[i].0 as usize) as u32,
            None => at as u32,
        }
    };
    let mut out = String::with_capacity(text.len());
    let mut nr: Vec<(u32, u32)> = Vec::with_capacity(runs.len() + edits.len() * 2);
    // a kept segment of the old text, with the old runs that start inside it
    let keep = |out: &mut String, nr: &mut Vec<(u32, u32)>, from: usize, to: usize| {
        if to <= from {
            return;
        }
        let base = out.len();
        nr.push((base as u32, map(from)));
        let lo = runs.partition_point(|r| r.0 as usize <= from);
        for r in &runs[lo..] {
            if r.0 as usize >= to {
                break;
            }
            nr.push(((base + r.0 as usize - from) as u32, r.1));
        }
        out.push_str(&text[from..to]);
    };
    let mut done = 0;
    for ed in &edits {
        if ed.s < done {
            continue;
        }
        keep(&mut out, &mut nr, done, ed.s);
        if !ed.r.is_empty() {
            nr.push((out.len() as u32, map(ed.s)));
            out.push_str(&ed.r);
        }
        done = ed.e;
    }
    keep(&mut out, &mut nr, done, text.len());
    (out, nr)
}

pub(crate) fn prepare(src: &str) -> Result<Prepared, String> {
    let (body_start, title, _fm, _fence) = front_matter(src)?;
    let mut text: String = src[body_start..].to_string();
    let mut runs: Vec<(u32, u32)> = vec![(0, body_start as u32)];
    // 1. CRLF and CR read as LF; `="x"` inside a tag becomes `='x'`
    if text.contains('\r') {
        let b = text.as_bytes();
        let mut ed = vec![];
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\r' {
                let e = if b.get(i + 1) == Some(&b'\n') { i + 2 } else { i + 1 };
                ed.push(Edit { s: i, e, r: "\n".into() });
                i = e;
            } else {
                i += 1;
            }
        }
        (text, runs) = apply(text, runs, ed);
    }
    let ed = tag_quote_edits(&text);
    (text, runs) = apply(text, runs, ed);
    // 2. directives, then whole-line comments
    let ed = directive_edits(&text);
    (text, runs) = apply(text, runs, ed);
    let ed = comment_edits(&text);
    (text, runs) = apply(text, runs, ed);
    // 3. `style …:…#…;` loses its last `;`, then entities become placeholders
    let mut ed = style_edits(&text);
    ed.sort_by_key(|e| e.s);
    (text, runs) = apply(text, runs, ed);
    let ed = entity_edits(&text);
    (text, runs) = apply(text, runs, ed);
    // 4. leading blanks trimmed, a line break appended
    let lead = spaces(&text, 0);
    if lead > 0 {
        (text, runs) = apply(text, runs, vec![Edit { s: 0, e: lead, r: "".into() }]);
    }
    text.push('\n');
    Ok(Prepared { text, title, runs, body_start })
}

/// The diagram text as Mermaid's detectors saw it: the source after the front matter, with the
/// `%%{…}%%` directives cut out (a comment is not: it ends at a line feed, not at a CR).
pub(crate) fn detection_text(src: &str, body_start: usize) -> std::borrow::Cow<'_, str> {
    let body = &src[body_start..];
    let ed = directive_edits(body);
    if ed.is_empty() {
        return std::borrow::Cow::Borrowed(body);
    }
    let mut out = String::with_capacity(body.len());
    let mut done = 0;
    for e in &ed {
        out.push_str(&body[done..e.s]);
        done = e.e;
    }
    out.push_str(&body[done..]);
    std::borrow::Cow::Owned(out)
}

/// What a diagram's own `config` (front matter, then each `%%{init}%%`) says that this diagram
/// draws with: its theme's name and the `railroad` section, later settings over earlier ones.
pub(crate) struct Settings {
    pub theme: Option<String>,
    pub railroad: serde_json::Map<String, serde_json::Value>,
}

pub(crate) fn settings(src: &str) -> Settings {
    let mut s = Settings { theme: None, railroad: Default::default() };
    if !src.contains("theme") && !src.contains("railroad") {
        return s;
    }
    let mut take = |v: &serde_json::Value| {
        if let Some(t) = v.get("theme").and_then(|t| t.as_str()) {
            s.theme = Some(t.to_string());
        }
        if let Some(r) = v.get("railroad").and_then(|r| r.as_object()) {
            for (k, x) in r {
                s.railroad.insert(k.clone(), x.clone());
            }
        }
    };
    let mut body_start = 0;
    if let Ok((start, _, Some(v), _)) = front_matter(src) {
        body_start = start;
        if let Some(c) = v.get("config") {
            take(c);
        }
    }
    // `%%{init: {...}}%%`, `%%{initialize: ...}%%`
    let mut rest = &src[body_start.min(src.len())..];
    while let Some(p) = rest.find("%%{") {
        rest = &rest[p + 3..];
        let Some(end) = rest.find("}%%") else { break };
        let body = rest[..end + 1].trim();
        if let Some(c) = body.find(':') {
            let name = body[..c].trim();
            if name == "init" || name == "initialize" {
                let json = body[c + 1..].trim();
                let parsed = serde_json::from_str::<serde_json::Value>(json).or_else(|_| serde_json::from_str::<serde_json::Value>(&json.replace('\'', "\"")));
                if let Ok(v) = parsed {
                    take(&v);
                }
            }
        }
        rest = &rest[end..];
    }
    s
}
