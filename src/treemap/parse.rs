//! The treemap lexer and parser: Mermaid 13's own (the token rules of Mermaid 12's Langium
//! grammar `treemap.langium` in its order, and its rows, as `diagram-treemap` ports them), over
//! the preprocessed text. Line breaks end nothing: a row may share a line with the one before it
//! and a blank at the end of a line indents the row on the next. It stops at the first problem;
//! Mermaid rejects the same texts.

use std::borrow::Cow;

use super::model::{Class, Document, Node};
use crate::shared::entities::decode_placeholders;
use crate::shared::yaml::is_js_space;

type R<T> = Result<T, String>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum K {
    AccDescr,
    AccTitle,
    Title,
    Keyword,
    ClassDef,
    Style,
    Sep,
    Comma,
    Indent,
    Id,
    Number,
    Str,
}

#[derive(Clone, Copy)]
struct Tok {
    k: K,
    a: usize,
    b: usize,
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}
fn is_id_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

struct Lexer<'a> {
    s: &'a str,
    b: &'a [u8],
    toks: Vec<Tok>,
    /// the first `}` search: (searched from, found)
    brace: Option<(usize, Option<usize>)>,
}

impl<'a> Lexer<'a> {
    fn blanks(&self, mut q: usize) -> usize {
        while q < self.b.len() && is_blank(self.b[q]) {
            q += 1;
        }
        q
    }

    /// the end of the run of JS whitespace from `q`
    fn spaces(&self, mut q: usize) -> usize {
        while q < self.b.len() {
            let c = self.b[q];
            if c < 0x80 {
                if matches!(c, b' ' | 9..=13) {
                    q += 1;
                } else {
                    break;
                }
            } else {
                match self.s[q..].chars().next() {
                    Some(ch) if is_js_space(ch) => q += ch.len_utf8(),
                    _ => break,
                }
            }
        }
        q
    }

    /// `[^\n\r]*?(?=%%)|[^\n\r]*` from `q`
    fn line_tail(&self, mut q: usize) -> usize {
        while q < self.b.len() {
            let c = self.b[q];
            if c == b'\n' || c == b'\r' || (c == b'%' && self.b.get(q + 1) == Some(&b'%')) {
                break;
            }
            q += 1;
        }
        q
    }

    fn line_end(&self, mut q: usize) -> usize {
        while q < self.b.len() && self.b[q] != b'\n' && self.b[q] != b'\r' {
            q += 1;
        }
        q
    }

    fn close_brace(&mut self, q: usize) -> Option<usize> {
        if let Some((from, at)) = self.brace {
            if q >= from && (at.is_none() || q <= at.unwrap()) {
                return at;
            }
        }
        let at = self.b[q.min(self.b.len())..].iter().position(|&c| c == b'}').map(|p| q + p);
        self.brace = Some((q, at));
        at
    }

    fn acc_descr(&mut self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.b.get(colon) == Some(&b':') {
            return Some(self.line_tail(colon + 1));
        }
        let b = self.spaces(r);
        if self.b.get(b) != Some(&b'{') {
            return None;
        }
        self.close_brace(b + 1).map(|c| c + 1)
    }

    /// ACC_DESCR, ACC_TITLE and TITLE from their keyword at `q`
    fn accessibility_at(&mut self, q: usize) -> Option<(K, usize)> {
        let s = self.s;
        if s[q..].starts_with("accDescr") {
            if let Some(e) = self.acc_descr(q + 8) {
                return Some((K::AccDescr, e));
            }
        }
        if s[q..].starts_with("accTitle") {
            let r = self.blanks(q + 8);
            if self.b.get(r) == Some(&b':') {
                return Some((K::AccTitle, self.line_tail(r + 1)));
            }
        }
        if s[q..].starts_with("title") {
            let r = q + 5;
            return Some((K::Title, if self.b.get(r).is_some_and(|&c| is_blank(c)) { self.line_tail(r + 1) } else { r }));
        }
        None
    }

    fn class_def(&self, r: usize) -> Option<usize> {
        let name = self.spaces(r);
        if name == r || !self.b.get(name).is_some_and(|&c| is_id_start(c)) || !self.b.get(name + 1).is_some_and(|&c| is_word(c)) {
            return None;
        }
        let mut e = name + 2;
        while e < self.b.len() && is_word(self.b[e]) {
            e += 1;
        }
        let styles = self.spaces(e);
        if styles > e {
            e = styles;
            while e < self.b.len() && self.b[e] != b';' && self.b[e] != b'\n' && self.b[e] != b'\r' {
                e += 1;
            }
        }
        if self.b.get(e) == Some(&b';') {
            e += 1;
        }
        Some(e)
    }

    fn push(&mut self, k: K, a: usize, b: usize) -> usize {
        self.toks.push(Tok { k, a, b });
        b
    }

    fn run(&mut self) -> R<()> {
        let n = self.b.len();
        let mut p = 0;
        while p < n {
            let c = self.b[p];
            p = match c {
                b'"' | b'\'' => match self.b[p + 1..].iter().position(|&x| x == c) {
                    Some(i) => self.push(K::Str, p, p + 1 + i + 1),
                    None => return Err(format!("Unclosed name at offset {p}.")),
                },
                b' ' | b'\t' => {
                    let q = self.blanks(p);
                    let qc = self.b.get(q).copied();
                    if matches!(qc, Some(b'a' | b't')) {
                        if let Some((k, e)) = self.accessibility_at(q) {
                            self.push(k, p, e);
                            p = e;
                            continue;
                        }
                    }
                    self.push(K::Indent, p, q)
                }
                b':' => {
                    if self.b.get(p + 1) == Some(&b':') && self.b.get(p + 2) == Some(&b':') {
                        self.push(K::Style, p, p + 3)
                    } else {
                        self.push(K::Sep, p, p + 1)
                    }
                }
                b',' => self.push(K::Comma, p, p + 1),
                b'\n' | b'\r' => p + 1,
                b'0'..=b'9' | b'.' => {
                    let mut j = p + 1;
                    while j < n && (self.b[j].is_ascii_digit() || matches!(self.b[j], b'_' | b'.' | b',')) {
                        j += 1;
                    }
                    self.push(K::Number, p, j)
                }
                b'%' => {
                    if self.b.get(p + 1) == Some(&b'%') {
                        self.line_end(p + 2)
                    } else {
                        return Err(format!("Unexpected character `%` at offset {p}."));
                    }
                }
                _ if is_id_start(c) => {
                    if c == b'a' || c == b't' {
                        if let Some((k, e)) = self.accessibility_at(p) {
                            self.push(k, p, e);
                            p = e;
                            continue;
                        }
                        if c == b't' && self.s[p..].starts_with("treemap") {
                            let len = if self.s[p..].starts_with("treemap-beta") { 12 } else { 7 };
                            self.push(K::Keyword, p, p + len);
                            p += len;
                            continue;
                        }
                    } else if c == b'c' && self.s[p..].starts_with("classDef") {
                        if let Some(e) = self.class_def(p + 8) {
                            self.push(K::ClassDef, p, e);
                            p = e;
                            continue;
                        }
                    }
                    let mut j = p + 1;
                    while j < n && is_word(self.b[j]) {
                        j += 1;
                    }
                    self.push(K::Id, p, j)
                }
                _ => {
                    let ch = self.s[p..].chars().next().unwrap();
                    return Err(format!("Unexpected character `{ch}` at offset {p}."));
                }
            };
        }
        Ok(())
    }
}

/// `#name;` read as the character reference Mermaid decodes (`&name;`), or left as written
fn cook(s: &str) -> Cow<'_, str> {
    if !s.contains('#') {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 8);
    let mut i = 0;
    let mut any = false;
    while i < b.len() {
        if b[i] == b'#' {
            let mut j = i + 1;
            while j < b.len() && is_word(b[j]) {
                j += 1;
            }
            if j > i + 1 && b.get(j) == Some(&b';') {
                let name = &s[i + 1..j];
                out.push_str(if name.bytes().all(|c| c.is_ascii_digit()) { "ﬂ°°" } else { "ﬂ°" });
                out.push_str(name);
                out.push_str("¶ß");
                i = j + 1;
                any = true;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    if !any {
        return Cow::Borrowed(s);
    }
    Cow::Owned(decode_placeholders(&out).into_owned())
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `match[1].trim().replace(/[\t ]{2,}/gm, ' ')`
fn one_line(text: &str) -> String {
    collapse_blanks(js_trim(text))
}

fn collapse_blanks(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if is_blank(b[i]) {
            let mut j = i;
            while j < b.len() && is_blank(b[j]) {
                j += 1;
            }
            if j - i >= 2 {
                out.push(' ');
            } else {
                out.push(b[i] as char);
            }
            i = j;
        } else {
            let ch = t[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `.replace(/^\s*/gm, '')`: whitespace at each line start goes, a run of it taking the empty
/// lines after it along
fn drop_line_starts(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(is_js_space);
        match rest.find(is_line_end) {
            None => {
                out.push_str(rest);
                return out;
            }
            Some(i) => {
                let len = rest[i..].chars().next().unwrap().len_utf8();
                out.push_str(&rest[..i + len]);
                rest = &rest[i + len..];
            }
        }
    }
}

/// `.replace(/\s+$/gm, '')`: in each whitespace run, the part before its last line end goes (all
/// of it at the end of the text); a run with no line end after its first character stays
fn drop_line_ends(text: &str) -> String {
    let mut out = String::new();
    let ch: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < ch.len() {
        let from = i;
        while i < ch.len() && !is_js_space(ch[i].1) {
            i += 1;
        }
        let a0 = ch.get(from).map_or(text.len(), |c| c.0);
        let a1 = ch.get(i).map_or(text.len(), |c| c.0);
        out.push_str(&text[a0..a1]);
        let a = i;
        while i < ch.len() && is_js_space(ch[i].1) {
            i += 1;
        }
        if i == ch.len() {
            break;
        }
        // the last line end of the run after its first character
        let mut last = a;
        for j in (a + 1..i).rev() {
            if is_line_end(ch[j].1) {
                last = j;
                break;
            }
        }
        let s0 = ch[last].0;
        let s1 = ch[i].0;
        out.push_str(&text[s0..s1]);
    }
    out
}

fn acc_descr_value(image: &str) -> String {
    let b = image.as_bytes();
    let mut j = image.find("accDescr").unwrap_or(0) + 8;
    while j < b.len() && is_blank(b[j]) {
        j += 1;
    }
    if b.get(j) == Some(&b':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(j, |p| j + p) + 1;
    let close = image.rfind('}').unwrap_or(image.len()).max(open);
    let body = &image[open..close];
    let t = drop_line_ends(&drop_line_starts(body));
    let t = collapse_blanks(&t);
    // /[\n\r]{2,}/g -> '\n'
    let mut out = String::with_capacity(t.len());
    let tb = t.as_bytes();
    let mut i = 0;
    while i < tb.len() {
        if tb[i] == b'\n' || tb[i] == b'\r' {
            let mut k = i;
            while k < tb.len() && (tb[k] == b'\n' || tb[k] == b'\r') {
                k += 1;
            }
            if k - i >= 2 {
                out.push('\n');
            } else {
                out.push(tb[i] as char);
            }
            i = k;
        } else {
            let ch = t[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// `parseFloat` of the text with every comma removed
fn number_value(image: &str) -> f64 {
    let t: Cow<str> = if image.contains(',') { Cow::Owned(image.replace(',', "")) } else { Cow::Borrowed(image) };
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i;
    let mut end = i;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j - (i + 1) > 0 || int_digits > 0 {
            end = j;
        }
        if int_digits == 0 && j == i + 1 {
            return f64::NAN;
        }
    }
    if end == 0 {
        return f64::NAN;
    }
    t[..end].parse::<f64>().unwrap_or(f64::NAN)
}

const LABEL_STYLES: [&str; 18] = [
    "color", "font-size", "font-family", "font-weight", "font-style", "text-decoration", "text-align", "text-transform", "line-height", "letter-spacing", "word-spacing", "text-shadow",
    "text-overflow", "white-space", "word-wrap", "word-break", "overflow-wrap", "hyphens",
];

/// v12's `addClass` on a `classDef`'s styles: `\,` is a comma, `,` and `;` separate styles;
/// a `#name;` is one entity, read as `&name;`
fn split_styles(text: &str) -> (Vec<String>, Vec<String>) {
    let b = text.as_bytes();
    let mut styles = vec![];
    let mut cur = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'#' {
            let mut j = i + 1;
            while j < b.len() && is_word(b[j]) {
                j += 1;
            }
            if j > i + 1 && b.get(j) == Some(&b';') {
                let name = &text[i + 1..j];
                if name.bytes().all(|c| c.is_ascii_digit()) {
                    cur.push_str(&format!("&#{name};"));
                } else {
                    cur.push_str(&format!("&{name};"));
                }
                i = j + 1;
                continue;
            }
        }
        if c == b'\\' && b.get(i + 1) == Some(&b',') {
            cur.push(',');
            i += 2;
        } else if c == b',' || c == b';' {
            styles.push(std::mem::take(&mut cur));
            i += 1;
        } else {
            let ch = text[i..].chars().next().unwrap();
            cur.push(ch);
            i += ch.len_utf8();
        }
    }
    styles.push(cur);
    let text_styles = styles.iter().filter(|s| LABEL_STYLES.contains(&s.as_str())).cloned().collect();
    (styles, text_styles)
}

/// a `classDef` token's name and styles
fn class_def_parts(image: &str) -> (&str, Option<&str>) {
    let b = image.as_bytes();
    let mut i = 8;
    let skip = |mut i: usize| {
        while i < b.len() {
            let c = b[i];
            if c < 0x80 {
                if matches!(c, b' ' | 9..=13) {
                    i += 1;
                    continue;
                }
                break;
            }
            match image[i..].chars().next() {
                Some(ch) if is_js_space(ch) => i += ch.len_utf8(),
                _ => break,
            }
        }
        i
    };
    i = skip(i);
    let name_at = i;
    while i < b.len() && is_word(b[i]) {
        i += 1;
    }
    let name = &image[name_at..i];
    let gap = i;
    i = skip(i);
    if i == gap {
        return (name, None);
    }
    let from = i;
    while i < b.len() && b[i] != b';' && b[i] != b'\n' && b[i] != b'\r' {
        i += 1;
    }
    let styles = &image[from..i];
    (name, if styles.is_empty() { None } else { Some(styles) })
}

struct Row {
    indent: usize,
    node: Node,
}

/// the text of the diagram's preprocessed body: `#name;` as written (the lexer reads those, not
/// Mermaid 12's placeholders)
fn restore_entities(text: &str) -> Cow<'_, str> {
    if !text.contains('ﬂ') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace("ﬂ°°", "#").replace("ﬂ°", "#").replace("¶ß", ";"))
}

pub(crate) struct Limits {
    pub max_nodes: usize,
    pub max_depth: usize,
}

/// `orig`: the same text with the tag quotes (`="x"` inside a tag) as written, which Mermaid's
/// `classDef` reads; the lexer reads them as `='x'`
pub(crate) fn parse_text(prepared: &str, orig: Option<&str>, fm_title: Option<String>, limits: &Limits) -> R<Document> {
    let text = restore_entities(prepared);
    let orig = orig.map(restore_entities).filter(|o| o.len() == text.len());
    let s: &str = &text;
    let mut lx = Lexer { s, b: s.as_bytes(), toks: Vec::with_capacity(s.len() / 4 + 8), brace: None };
    lx.run()?;
    let toks = lx.toks;
    let mut i = 0;
    let at = |i: usize| toks.get(i).map(|t| t.k);
    if at(0) != Some(K::Keyword) {
        return Err("A treemap starts with `treemap` or `treemap-beta`.".into());
    }
    i += 1;
    let (mut title, mut acc_title, mut acc_descr) = (String::new(), String::new(), String::new());
    let mut rows: Vec<Row> = vec![];
    let mut defs: Vec<(String, Vec<String>, Vec<String>)> = vec![];
    let raw = |t: Tok| cook(&s[t.a..t.b]);
    while i < toks.len() {
        let t = toks[i];
        match t.k {
            K::Title => {
                let img = raw(t);
                title = one_line(&img[img.find("title").unwrap() + 5..]);
                i += 1;
            }
            K::AccTitle => {
                let img = raw(t);
                let from = img.find("accTitle").unwrap();
                let c = img[from..].find(':').map_or(from, |p| from + p);
                acc_title = one_line(&img[c + 1..]);
                i += 1;
            }
            K::AccDescr => {
                acc_descr = acc_descr_value(&raw(t));
                i += 1;
            }
            _ => {
                let mut indent = 0;
                if t.k == K::Indent {
                    indent = t.b - t.a;
                    i += 1;
                }
                let Some(&t) = toks.get(i) else { return Err("Expected a row after the blank at the end of the text.".into()) };
                match t.k {
                    K::ClassDef => {
                        // the class definition's text is read before entities decode
                        let fixed: Option<String> = orig.as_ref().map(|o| o[t.a..t.b].replace('\u{1}', "\""));
                        let image = fixed.as_deref().unwrap_or(&s[t.a..t.b]);
                        let (name, styles) = class_def_parts(image);
                        let (st, tx) = split_styles(styles.unwrap_or(""));
                        match defs.iter_mut().find(|d| d.0 == name) {
                            Some(d) => {
                                d.1.extend(st);
                                d.2.extend(tx);
                            }
                            None => defs.push((name.to_string(), st, tx)),
                        }
                        i += 1;
                    }
                    K::Str => {
                        i += 1;
                        let image = raw(t);
                        let name = image[1..image.len() - 1].to_string();
                        let mut j = i;
                        if at(j) == Some(K::Indent) {
                            j += 1;
                        }
                        let leaf = matches!(at(j), Some(K::Sep | K::Comma));
                        let mut value = None;
                        if leaf {
                            i = j + 1;
                            if at(i) == Some(K::Indent) {
                                i += 1;
                            }
                            match toks.get(i) {
                                Some(v) if v.k == K::Number => {
                                    value = Some(number_value(&s[v.a..v.b]));
                                    i += 1;
                                }
                                _ => return Err("A leaf has a value after its `:` or `,`, such as `\"Apples\": 10`.".into()),
                            }
                        }
                        let mut class_selector = None;
                        if at(i) == Some(K::Style) {
                            i += 1;
                            match toks.get(i) {
                                Some(c) if c.k == K::Id => {
                                    class_selector = Some(s[c.a..c.b].to_string());
                                    i += 1;
                                }
                                _ => return Err("Expected a class name after `:::`.".into()),
                            }
                        }
                        let ib = image.as_bytes();
                        let n = ib.len();
                        let markdown = n >= 4 && ib[0] == b'"' && ib[1] == b'`' && ib[n - 1] == b'"' && ib[n - 2] == b'`' && !image[2..n - 2].contains('`');
                        rows.push(Row {
                            indent,
                            node: Node { r#type: if leaf { "Leaf" } else { "Section" }, name, markdown, value, class_selector, depth: 0, children: vec![] },
                        });
                        if rows.len() > limits.max_nodes {
                            return Err(format!("The diagram has more than {} sections and leaves, the limit.", limits.max_nodes));
                        }
                    }
                    _ => return Err(format!("Expected a name in quotes (`\"Root\"`) or `classDef` at offset {}.", t.a)),
                }
            }
        }
    }
    let roots = build_tree(rows, limits)?;
    let classes = defs.into_iter().map(|(name, styles, text_styles)| Class { name, styles, text_styles }).collect();
    let title = if !title.is_empty() { Some(title) } else { fm_title.filter(|t| !t.is_empty()) };
    Ok(Document { roots, classes, acc_title, acc_descr, title })
}

/// v12's `buildHierarchy`: rows nest by indent; only sections open, so a row indented under a
/// leaf joins the leaf's parent
fn build_tree(rows: Vec<Row>, limits: &Limits) -> R<Vec<Node>> {
    // paths of open sections: (indent, path of child indexes)
    let mut roots: Vec<Node> = vec![];
    let mut stack: Vec<(usize, Vec<usize>)> = vec![];
    for row in rows {
        while stack.last().is_some_and(|(ind, _)| *ind >= row.indent) {
            stack.pop();
        }
        let depth = stack.len();
        if depth > limits.max_depth {
            return Err(format!("The diagram is nested {depth} deep here, over the limit of {}.", limits.max_depth));
        }
        let mut node = row.node;
        node.depth = depth;
        let is_section = node.r#type == "Section";
        let list: &mut Vec<Node> = match stack.last() {
            None => &mut roots,
            Some((_, path)) => {
                let mut n = &mut roots[path[0]];
                for &k in &path[1..] {
                    n = &mut n.children[k];
                }
                &mut n.children
            }
        };
        let idx = list.len();
        list.push(node);
        if is_section {
            let mut path = stack.last().map_or(vec![], |(_, p)| p.clone());
            path.push(idx);
            stack.push((row.indent, path));
        }
    }
    Ok(roots)
}
