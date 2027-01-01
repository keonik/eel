//! What Mermaid does to a diagram's text before its lexer sees it: front matter, CRLF, tag
//! quotes, `%%{}%%` directives, `%%` comment lines, the `;` dropped from `style … #…;` lines,
//! `#name;` entities turned into placeholders, the leading blanks and the line break appended. A
//! port of Mermaid 13's `preprocess` and `source-view` (the text its lexer reads is the source
//! with the removed spans cut out). One copy for every diagram; [`Opts`] says which steps a front
//! end takes, and the lexer-specific rest (detectors, settings) lives in each diagram's `prep`.

use std::borrow::Cow;

use super::entities::{PH_CLOSE, PH_OPEN, PH_OPEN_DIGITS};
use super::yaml::{self, is_js_space};

pub(crate) fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

pub(crate) fn is_word_b(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// end of the JS whitespace run starting at `i`
pub(crate) fn spaces(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() {
        if b[i] < 0x80 {
            if matches!(b[i], b' ' | 9..=13) {
                i += 1;
            } else {
                break;
            }
        } else {
            match char_at(s, i) {
                Some(c) if is_js_space(c) => i += c.len_utf8(),
                _ => break,
            }
        }
    }
    i
}

pub(crate) fn word_end(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() && is_word_b(b[i]) {
        i += 1;
    }
    i
}

pub(crate) fn hspace(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() {
        if b[i] < 0x80 {
            if b[i] != b'\n' && b[i] != b'\r' && matches!(b[i], b' ' | 9..=13) {
                i += 1;
            } else {
                break;
            }
        } else {
            match char_at(s, i) {
                Some(c) if is_js_space(c) => i += c.len_utf8(),
                _ => break,
            }
        }
    }
    i
}

pub(crate) fn line_end(s: &str, from: usize) -> usize {
    s.as_bytes()[from..].iter().position(|&b| b == b'\n' || b == b'\r').map_or(s.len(), |p| from + p)
}

pub(crate) fn newline_len(s: &str, at: usize) -> usize {
    match s.as_bytes().get(at) {
        Some(b'\n') => 1,
        Some(b'\r') => {
            if s.as_bytes().get(at + 1) == Some(&b'\n') {
                2
            } else {
                1
            }
        }
        _ => 0,
    }
}

pub(crate) fn next_line(s: &str, at: usize) -> usize {
    at + newline_len(s, at)
}

pub(crate) fn is_fence(s: &str, start: usize, end: usize, indent: &str) -> bool {
    if !s[start..].starts_with(indent) {
        return false;
    }
    let dash = start + indent.len();
    s[dash..].starts_with("---") && hspace(s, dash + 3) == end
}

pub(crate) fn skippable_line(s: &str, start: usize) -> Option<usize> {
    let first = hspace(s, start);
    let end = line_end(s, first);
    if end >= s.len() {
        return None;
    }
    if end > first {
        if !s[first..].starts_with("%%") {
            return None;
        }
        if s.as_bytes().get(first + 2) == Some(&b'{') {
            let close = s[first + 3..].find("}%%").map(|c| c + first + 3)?;
            if close >= end || hspace(s, close + 3) != end {
                return None;
            }
        }
    }
    Some(next_line(s, end))
}

/// the front matter is unreadable: Mermaid's error code, its message and the source offset it
/// points at
pub(crate) struct FrontMatterError {
    pub code: &'static str,
    pub message: String,
    pub at: usize,
}

/// the offset where the diagram text starts, the front matter's title and value, and where the
/// front matter's opening line starts
pub(crate) type FrontMatter = (usize, Option<String>, Option<serde_json::Value>, usize);

/// [`front_matter`] with Mermaid's error code and the offset the error points at
pub(crate) fn front_matter_at(src: &str) -> Result<FrontMatter, FrontMatterError> {
    if !src.contains("---") {
        return Ok((0, None, None, 0));
    }
    let mut line_start = if src.starts_with('\u{feff}') { 3 } else { 0 };
    while let Some(next) = skippable_line(src, line_start) {
        line_start = next;
    }
    let dash = hspace(src, line_start);
    let open_end = line_end(src, dash);
    let indent = &src[line_start..dash];
    if !is_fence(src, line_start, open_end, indent) {
        return Ok((0, None, None, 0));
    }
    let yaml_start = next_line(src, open_end);
    let mut closer = None;
    let mut unindented = None;
    let mut at = yaml_start;
    while at < src.len() {
        let end = line_end(src, at);
        if is_fence(src, at, end, indent) {
            closer = Some(at);
            if at != yaml_start {
                break;
            }
        } else if unindented.is_none() && !indent.is_empty() && is_fence(src, at, end, "") {
            unindented = Some(at);
        }
        at = next_line(src, end);
    }
    if let Some(closer) = closer {
        let body_start = next_line(src, line_end(src, closer));
        let mut end = closer;
        if end > yaml_start && src.as_bytes()[end - 1] == b'\n' {
            end -= 1;
        }
        if end > yaml_start && src.as_bytes()[end - 1] == b'\r' {
            end -= 1;
        }
        let text = &src[yaml_start..end.max(yaml_start)];
        let value = yaml::parse_at(text, indent).map_err(|(e, at)| FrontMatterError { code: "YAML_SYNTAX", message: format!("Invalid YAML: {e}"), at: yaml_start + at })?;
        let title = value.as_object().and_then(|m| m.get("title")).filter(|t| yaml::js_truthy(t)).map(yaml::js_string);
        return Ok((body_start, title, Some(value), line_start));
    }
    if let Some(u) = unindented {
        return Ok((next_line(src, line_end(src, u)), None, None, line_start));
    }
    Err(FrontMatterError { code: "UNCLOSED_FRONT_MATTER", message: "The front matter is never closed.".into(), at: src.len() })
}

/// the offset where the diagram text starts and the front matter's title
pub(crate) fn front_matter(src: &str) -> Result<FrontMatter, String> {
    front_matter_at(src).map_err(|e| e.message)
}

pub(crate) fn tag_quotes(text: &str) -> Cow<'_, str> {
    if !text.contains('<') || !text.contains("=\"") {
        return Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::new();
    let mut done = 0;
    let mut i = 0;
    let mut changed = false;
    while let Some(p) = text[i..].find('<') {
        let lt = i + p;
        i = lt + 1;
        if !b.get(lt + 1).copied().is_some_and(is_word_b) {
            continue;
        }
        let j = word_end(text, lt + 1);
        let Some(close) = text[j..].find('>') else {
            // no `>` anywhere after: no later tag can match either
            break;
        };
        let gt = j + close;
        let attrs = &text[j..gt];
        if attrs.contains("=\"") {
            let ab = attrs.as_bytes();
            let mut k = 0;
            let mut seg = String::new();
            let mut any = false;
            while k < ab.len() {
                if ab[k] == b'=' && ab.get(k + 1) == Some(&b'"') {
                    if let Some(q) = attrs[k + 2..].find('"') {
                        seg.push_str("='");
                        seg.push_str(&attrs[k + 2..k + 2 + q]);
                        seg.push('\'');
                        k += q + 3;
                        any = true;
                        continue;
                    }
                }
                // copy one char
                let ch = char_at(attrs, k).unwrap();
                seg.push(ch);
                k += ch.len_utf8();
            }
            if any {
                out.push_str(&text[done..j]);
                out.push_str(&seg);
                done = gt;
                changed = true;
            }
        }
        i = gt + 1;
    }
    if !changed {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// The end of the directive that starts at `at` (`%%{`): one needs a word after the `%%{`, and
/// ends at the first `}%%` after it; with none, it takes the word after its name, or else the
/// text up to a line or paragraph separator (U+2028, U+2029) or the end. None without a name.
pub(crate) fn directive_end(text: &str, at: usize) -> Option<usize> {
    let name_start = spaces(text, at + 3);
    let name_end = word_end(text, name_start);
    if name_end == name_start {
        return None;
    }
    let mut a = spaces(text, name_end);
    if text.as_bytes().get(a) == Some(&b':') {
        a = spaces(text, a + 1);
    }
    Some(match text[at + 3..].find("}%%") {
        Some(c) => at + 3 + c + 3,
        None => {
            let mut b = word_end(text, a);
            if b == a {
                b = text[b..].find(['\u{2028}', '\u{2029}']).map_or(text.len(), |x| b + x);
            }
            spaces(text, b)
        }
    })
}

pub(crate) fn remove_directives(text: &str) -> Cow<'_, str> {
    if !text.contains("%%{") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(p) = text[i..].find("%%{") {
        let at = i + p;
        out.push_str(&text[i..at]);
        match directive_end(text, at) {
            None => {
                out.push_str("%%{");
                i = at + 3;
            }
            Some(end) => i = end,
        }
    }
    out.push_str(&text[i.min(text.len())..]);
    Cow::Owned(out)
}

/// `^\s*%%(?!{)[^\n]+\n?` on every line, removed
pub(crate) fn remove_comments(text: &str) -> Cow<'_, str> {
    if !text.contains("%%") {
        return Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::new();
    let mut done = 0;
    let mut changed = false;
    let mut i = 0; // start of a line
    loop {
        // `^\s*%%`: the blank run may include line breaks
        let j = spaces(text, i);
        if b.get(j) == Some(&b'%') && b.get(j + 1) == Some(&b'%') && b.get(j + 2) != Some(&b'{') {
            let k = b[j + 2..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| j + 2 + p);
            if k > j + 2 {
                out.push_str(&text[done..i]);
                done = if k < b.len() { k + 1 } else { k };
                changed = true;
                i = done;
                if i >= b.len() {
                    break;
                }
                continue;
            }
        }
        // the next line start after the blank run (the lines inside it reach the same place)
        match text[j.max(i)..].find(['\n', '\r', '\u{2028}', '\u{2029}']) {
            Some(p) => {
                let at = j.max(i) + p;
                i = at + char_at(text, at).unwrap().len_utf8();
            }
            None => break,
        }
    }
    if !changed {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

/// `style…:<non-blanks>#…;` (and then `classDef…`) loses its last `;`
pub(crate) fn drop_style_semicolons(text: &str) -> Cow<'_, str> {
    drop_style_semicolons_marked(text, None)
}

/// [`drop_style_semicolons`]; with `hole`, a `;` right after a `"``'s quote is replaced by that
/// character instead of cut (mindmap's lexer tells a gap there from none)
pub(crate) fn drop_style_semicolons_marked(text: &str, hole: Option<char>) -> Cow<'_, str> {
    if !text.contains(';') || !(text.contains("style") || text.contains("classDef")) {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut done = 0;
    let mut changed = false;
    let mut ls = 0;
    loop {
        let le = text[ls..].find(['\n', '\r', '\u{2028}', '\u{2029}']).map_or(text.len(), |p| ls + p);
        let line = &text[ls..le];
        if line.contains(';') && (line.contains("style") || line.contains("classDef")) {
            let mut chars: Vec<char> = line.chars().collect();
            let mut drop_any = false;
            for word in ["style", "classDef"] {
                if let Some(m) = style_semicolon(&chars, word) {
                    let before: Vec<char> = chars[..m].iter().rev().filter(|&&c| Some(c) != hole).take(2).copied().collect();
                    let after_quote = before == ['`', '"'] || (before.first() == Some(&'"') && chars.get(m + 1) == Some(&'`'));
                    if let (Some(h), true) = (hole, after_quote) {
                        chars[m] = h;
                    } else {
                        chars.remove(m);
                    }
                    drop_any = true;
                }
            }
            if drop_any {
                out.push_str(&text[done..ls]);
                out.extend(chars);
                done = le;
                changed = true;
            }
        }
        if le >= text.len() {
            break;
        }
        ls = le + char_at(text, le).unwrap().len_utf8();
    }
    if !changed {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

pub(crate) fn style_semicolon(l: &[char], word: &str) -> Option<usize> {
    let w: Vec<char> = word.chars().collect();
    let k = (0..l.len().saturating_sub(w.len() - 1)).find(|&k| l[k..k + w.len()] == w[..])?;
    let mut colon = false;
    let mut hash = None;
    for (j, &c) in l.iter().enumerate().skip(k + w.len()) {
        if c == ':' {
            colon = true;
        } else if c == '#' && colon {
            hash = Some(j);
            break;
        } else if is_js_space(c) {
            colon = false;
        }
    }
    let hash = hash?;
    (hash + 1..l.len()).rev().find(|&j| l[j] == ';')
}

pub(crate) fn step<'a>(text: Cow<'a, str>, f: impl for<'b> Fn(&'b str) -> Cow<'b, str>) -> Cow<'a, str> {
    let owned = match f(&text) {
        Cow::Owned(s) => Some(s),
        Cow::Borrowed(_) => None,
    };
    match owned {
        Some(s) => Cow::Owned(s),
        None => text,
    }
}

/// `#name;` -> `ﬂ°name¶ß`, `#123;` -> `ﬂ°°123¶ß`
pub(crate) fn entities_to_placeholders(text: &str) -> Cow<'_, str> {
    if !text.contains('#') {
        return Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len() + 16);
    let mut done = 0;
    let mut changed = false;
    let mut i = 0;
    while let Some(p) = b[i..].iter().position(|&c| c == b'#') {
        let at = i + p;
        let j = word_end(text, at + 1);
        if j > at + 1 && b.get(j) == Some(&b';') {
            out.push_str(&text[done..at]);
            let digits = b[at + 1..j].iter().all(|c| c.is_ascii_digit());
            out.push_str(if digits { PH_OPEN_DIGITS } else { PH_OPEN });
            out.push_str(&text[at + 1..j]);
            out.push_str(PH_CLOSE);
            done = j + 1;
            changed = true;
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
/// The spans Mermaid 12's directive regex removed:
/// `%{2}{\s*(?:(\w+)\s*:|(\w+))\s*(?:(\w+)|((?:(?!}%{2}).|\r?\n)*))?\s*(?:}%{2})?`, global.
pub(crate) fn remove_directives_v12(text: &str) -> Cow<'_, str> {
    if !text.contains("%%{") {
        return Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(p) = text[from..].find("%%{") {
        let at = from + p;
        let name_start = spaces(text, at + 3);
        let name_end = word_end(text, name_start);
        if name_end == name_start {
            from = at + 1;
            continue;
        }
        let colon = spaces(text, name_end);
        let mut i = spaces(text, if b.get(colon) == Some(&b':') { colon + 1 } else { name_end });
        let word = word_end(text, i);
        if word > i {
            i = word;
        } else {
            while i < b.len() {
                if text[i..].starts_with(['\u{2028}', '\u{2029}']) || (b[i] == b'}' && text[i + 1..].starts_with("%%")) {
                    break;
                }
                i += char_at(text, i).map_or(1, char::len_utf8);
            }
        }
        i = spaces(text, i);
        if b.get(i) == Some(&b'}') && text[i + 1..].starts_with("%%") {
            i += 3;
        }
        out.push_str(&text[copied..at]);
        copied = i;
        from = i;
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// Which of the steps a diagram's front end takes. Mermaid hands each diagram's lexer a text
/// that went through the same `preprocess`; what differs is what that lexer is built to read.
#[derive(Clone, Copy)]
pub(crate) struct Opts {
    /// `%%` comment lines (and then the leading blanks) are cut
    pub comments: Comments,
    /// `#name;` becomes Mermaid's placeholder (for the lexers that run its rules on them); else
    /// entities stay as written
    pub placeholders: bool,
    /// directives are cut as Mermaid 12's regex read them (a word argument ends one, even where
    /// a later `}%%` follows)
    pub v12_directives: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Comments {
    /// comment lines stay for the lexer to skip; nothing is trimmed
    Keep,
    /// comment lines go, then the leading blanks
    Remove,
    /// as `Remove`, but only for a text longer (in UTF-16 units) than this: Mermaid's limit on
    /// what its preprocessor still rewrites
    RemoveIfLongerThan(usize),
}

impl Opts {
    /// what most diagrams do: comments and leading blanks cut, entities become placeholders
    pub(crate) const STANDARD: Opts = Opts { comments: Comments::Remove, placeholders: true, v12_directives: false };

    pub(crate) const fn placeholders(self, on: bool) -> Opts {
        Opts { placeholders: on, ..self }
    }
}

pub(crate) struct Prepared {
    /// the text to lex, with the appended line break (without it from [`prepare_raw`])
    pub text: String,
    /// the front matter's `title`
    pub title: Option<String>,
    /// the front matter's YAML value
    pub front: Option<serde_json::Value>,
    /// where the text after the front matter starts in the source
    pub body_start: usize,
    /// where the front matter's opening line starts
    pub fence_start: usize,
}

/// [`prepare`], with no line break appended yet (for a front end that rewrites the text first)
pub(crate) fn prepare_raw(src: &str, o: Opts) -> Result<Prepared, String> {
    let (body_start, title, front, fence_start) = front_matter(src)?;
    let body = &src[body_start..];
    // 1. CRLF and CR read as LF; `="x"` inside a tag becomes `='x'`
    let mut text: Cow<str> = if body.contains('\r') { Cow::Owned(body.replace("\r\n", "\n").replace('\r', "\n")) } else { Cow::Borrowed(body) };
    text = step(text, tag_quotes);
    // 2. directives, then whole-line comments
    text = if o.v12_directives { step(text, remove_directives_v12) } else { step(text, remove_directives) };
    let remove = match o.comments {
        Comments::Keep => false,
        Comments::Remove => true,
        Comments::RemoveIfLongerThan(n) => text.len() > n && text.encode_utf16().count() > n,
    };
    if remove {
        text = step(text, remove_comments);
    }
    // 3. `style …:…#…;` loses its last `;`, then entities become placeholders
    text = step(text, drop_style_semicolons);
    if o.placeholders {
        text = step(text, entities_to_placeholders);
    }
    // 4. leading blanks trimmed (with the comments)
    let lead = if remove { spaces(&text, 0) } else { 0 };
    let mut s = String::with_capacity(text.len() - lead + 1);
    s.push_str(&text[lead..]);
    Ok(Prepared { text: s, title, front, body_start, fence_start })
}

/// the text a diagram's lexer reads: [`prepare_raw`] and a line break appended
pub(crate) fn prepare(src: &str, o: Opts) -> Result<Prepared, String> {
    let mut p = prepare_raw(src, o)?;
    p.text.push('\n');
    Ok(p)
}

pub(crate) fn at_diagram_start(text: &str, p: usize) -> bool {
    detect_start(&text[..p]).is_empty()
}

/// Where Mermaid's detectors look for the diagram keyword in the prepared text: after blanks and
/// the `%%` lines that remain (a `%%{` with no directive name counts as a comment).
pub(crate) fn detect_start(text: &str) -> &str {
    let mut i = 0;
    loop {
        i = spaces(text, i);
        if !text[i..].starts_with("%%") {
            return &text[i..];
        }
        match text[i..].find('\n') {
            Some(p) => i += p,
            None => return "",
        }
    }
}

/// What Mermaid's detectors are given (`diagramStart`, `detectText`): the body from where the
/// diagram text starts (after the front matter, `%%` comment lines and `%%{…}%%` directives, which
/// are found anywhere in the body, comment lines included), and that text with its directives
/// removed and each `%%` comment cut from its line.
pub(crate) fn detect_texts(src: &str) -> Result<(usize, Vec<(usize, usize)>), String> {
    let (body_start, ..) = front_matter(src)?;
    Ok(detect_ranges(src, body_start))
}

/// [`detect_texts`] for a source whose front matter ends at `body_start`
pub(crate) fn detect_ranges(src: &str, body_start: usize) -> (usize, Vec<(usize, usize)>) {
    let mut dirs: Vec<(usize, usize)> = vec![];
    let mut at = src[body_start..].find("%%{").map(|p| p + body_start);
    while let Some(open) = at {
        let from = match directive_end(src, open) {
            Some(end) => {
                dirs.push((open, end));
                end
            }
            None => open + 3,
        };
        at = src.get(from..).and_then(|r| r.find("%%{")).map(|p| p + from);
    }
    let skip = |from: usize| -> usize {
        let mut i = from;
        loop {
            i = spaces(src, i);
            if !src[i.min(src.len())..].starts_with("%%") || (src.as_bytes().get(i + 2) == Some(&b'{') && dirs.iter().any(|d| d.0 == i)) {
                return i;
            }
            match src[i..].find('\n') {
                None => return src.len(),
                Some(p) => i += p,
            }
        }
    };
    let mut i = skip(body_start);
    for &(s, e) in &dirs {
        if e <= i {
            continue;
        }
        if s > i {
            break;
        }
        i = skip(e);
    }
    (i, dirs)
}

/// `detectText` with `keepLastLineComment`
pub(crate) fn detect_text(src: &str, start: usize, dirs: &[(usize, usize)]) -> String {
    let mut text = String::with_capacity(src.len() - start);
    let mut at = start;
    for &(s, e) in dirs {
        if e <= at {
            continue;
        }
        text.push_str(&src[at..s.max(at)]);
        at = e;
    }
    text.push_str(&src[at.min(src.len())..]);
    let mut out = String::new();
    let mut from = 0;
    let mut search = 0;
    while let Some(p) = text[search..].find("%%") {
        let c = search + p;
        let eol = text[c..].find('\n').map(|x| x + c);
        if eol.is_none() {
            break;
        }
        let line = text[..c].rfind('\n').map_or(0, |x| x + 1);
        out.push_str(&text[from..line]);
        out.push_str(text[line..c].trim_end_matches(is_js_space));
        from = eol.unwrap();
        search = from;
    }
    if from == 0 { text } else { out + &text[from..] }
}

/// whether Mermaid's detector (`/^\s*word/`, case-sensitive, no word boundary) takes `src`: it
/// tests the body from the diagram start, and with a `%%` in it also the text with directives
/// removed and comments cut
pub(crate) fn detects(src: &str, word: &str) -> Result<bool, String> {
    let (start, dirs) = detect_texts(src)?;
    Ok(detects_at(src, start, &dirs, word))
}

/// [`detects`] with the diagram start and the directives already found
pub(crate) fn detects_at(src: &str, start: usize, dirs: &[(usize, usize)], word: &str) -> bool {
    let start = start.min(src.len());
    let body = &src[start..];
    let test = |t: &str| t[spaces(t, 0)..].starts_with(word);
    test(body) || (body.contains("%%") && test(&detect_text(src, start, dirs)))
}

/// What a diagram's own `config` (front matter, then each `%%{init}%%`) says that this diagram
/// draws with: its theme's name and the section named for the diagram (`cynefin`, `ishikawa`), later settings over earlier ones.
pub(crate) struct Settings {
    pub theme: Option<String>,
    pub section: serde_json::Map<String, serde_json::Value>,
}

pub(crate) fn settings(src: &str, section: &str) -> Settings {
    let mut s = Settings { theme: None, section: Default::default() };
    if !src.contains("theme") && !src.contains(section) {
        return s;
    }
    let mut take = |v: &serde_json::Value| {
        if let Some(t) = v.get("theme").and_then(|t| t.as_str()) {
            s.theme = Some(t.to_string());
        }
        if let Some(r) = v.get(section).and_then(|r| r.as_object()) {
            for (k, x) in r {
                s.section.insert(k.clone(), x.clone());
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

/// Whether Mermaid's detector sees this diagram type: v12's `detectType` took the text after the
/// front matter, removed directives (`%%{name…}%%`) and then every `\s*%%.*\n`, and tested the
/// type's pattern (`test`, which gets that text).
pub(crate) fn detects_v12(src: &str, test: fn(&str) -> bool) -> bool {
    let Ok((body_start, ..)) = front_matter(src) else { return false };
    let body = &src[body_start..];
    if test(&src[diagram_start_from(src, body_start)..]) {
        return true;
    }
    let mut text: Cow<str> = if body.contains('\r') { Cow::Owned(body.replace("\r\n", "\n").replace('\r', "\n")) } else { Cow::Borrowed(body) };
    text = step(text, remove_directives);
    let t = &text;
    if !t.contains("%%") {
        return test(t);
    }
    test(&cut_line_comments(t))
}

/// v12's `\s*%%.*\n`, replaced by nothing globally: each comment to the end of its line (one that
/// ends the text, or at a `\r` or a separator, is no match) with the blanks before it
pub(crate) fn cut_line_comments(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    let mut from = 0;
    while let Some(p) = t[i..].find("%%") {
        let at = i + p;
        // the end of the line: `.` stops at a line or paragraph separator, which then fails
        let eol = t[at..].find(['\n', '\r', '\u{2028}', '\u{2029}']).map(|x| x + at);
        match eol {
            Some(e) if t.as_bytes()[e] == b'\n' => {
                let mut start = at;
                for (k, c) in t[from..at].char_indices().rev() {
                    if is_js_space(c) {
                        start = from + k;
                    } else {
                        break;
                    }
                }
                out.push_str(&t[from..start]);
                from = e + 1;
                i = from;
            }
            _ => i = at + 2,
        }
    }
    out.push_str(&t[from..]);
    out
}

/// Where the diagram text starts as core's `diagramStart` sees it: after blanks and `%%` comment
/// lines (a `%%{` that starts a directive is skipped whole).
pub(crate) fn diagram_start_from(src: &str, from: usize) -> usize {
    let mut i = from;
    loop {
        i = spaces(src, i);
        if !src[i..].starts_with("%%") {
            return i;
        }
        if src.as_bytes().get(i + 2) == Some(&b'{') {
            if let Some(e) = directive_end(src, i) {
                i = e;
                continue;
            }
        }
        match src[i..].find('\n') {
            Some(p) => i += p,
            None => return src.len(),
        }
    }
}

pub(crate) fn truthy_inherit(config: &serde_json::Value) -> Option<bool> {
    let v = config.get("flowchart")?.get("inheritDir")?;
    Some(yaml::js_truthy(v))
}

/// `flowchart.inheritDir`, from the front matter's `config` and then from `init` directives (the
/// ones above the front matter and in the body, in source order; the last one that sets it wins)
pub(crate) fn inherit_dir(src: &str, body_start: usize, fence_start: usize, fm: Option<&serde_json::Value>, read: fn(&str) -> Option<serde_json::Value>) -> bool {
    let mut on = fm.and_then(|v| v.get("config")).and_then(truthy_inherit).unwrap_or(false);
    for region in [&src[..fence_start], &src[body_start..]] {
        let mut i = 0;
        while let Some(p) = region[i..].find("%%{") {
            let at = i + p;
            i = at + 3;
            let name_start = spaces(region, at + 3);
            let name_end = word_end(region, name_start);
            if name_end == name_start || !matches!(&region[name_start..name_end], "init" | "initialize") {
                continue;
            }
            let mut a = spaces(region, name_end);
            if region.as_bytes().get(a) == Some(&b':') {
                a = spaces(region, a + 1);
            }
            let Some(close) = region[i..].find("}%%").map(|c| c + i) else { continue };
            if close <= a {
                continue;
            }
            if let Some(v) = read(region[a..close].trim_matches(is_js_space)) {
                if let Some(b) = truthy_inherit(&v) {
                    on = b;
                }
            }
        }
    }
    on
}
