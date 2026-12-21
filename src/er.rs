//! Mermaid `erDiagram` front end: text -> [`Document`].
//!
//! A port of Mermaid's own ER grammar (the lexer rules in their jison order, a recursive
//! descent parser, and the model builder), so it accepts and rejects the same text and builds
//! the same entities, attributes, relationships, subgraphs and classes. The conformance test
//! (`tests/conformance.rs`) compares it with Mermaid 13's parser on Mermaid's own test corpus.
//!
//! Mermaid's source is MIT licensed; see `tests/corpus/NOTICE.md`.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use crate::shared::entities::{PH_OPEN, PH_OPEN_DIGITS, PH_CLOSE, known_entity};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attribute {
    pub r#type: String,
    pub name: String,
    pub keys: Vec<String>,
    pub comment: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_markdown: Option<bool>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entity {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_markdown: Option<bool>,
    pub alias: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias_markdown: Option<bool>,
    pub attributes: Vec<Attribute>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Cardinality {
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
    OnlyOne,
    MdParent,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct End {
    pub name: String,
    pub subgraph: bool,
    pub cardinality: Cardinality,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Relationship {
    pub from: End,
    pub to: End,
    pub identifying: bool,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_markdown: Option<bool>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Subgraph {
    pub name: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_markdown: Option<bool>,
    pub members: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Class {
    pub name: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub direction: String,
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
    pub subgraphs: Vec<Subgraph>,
    pub classes: Vec<Class>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

// character classes (JavaScript's, which the grammar is written in)

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// JavaScript `\s`
fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}') || ('\u{2000}'..='\u{200a}').contains(&c)
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn lower(c: char) -> char {
    c.to_ascii_lowercase()
}

// text preparation: what Mermaid 12 did to the text before its lexer saw it

pub fn decode_placeholders(text: &str) -> String {
    if !text.contains('ﬂ') && !text.contains(PH_CLOSE) {
        return text.to_string();
    }
    // `ﬂ°name¶ß` where Mermaid cannot decode the name goes back to `#name;`
    let chars: Vec<char> = text.chars().collect();
    let open: Vec<char> = PH_OPEN.chars().collect();
    let close: Vec<char> = PH_CLOSE.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i..].starts_with(&open) {
            let after = i + open.len();
            if chars.get(after) != Some(&'°') {
                let mut j = after;
                while j < chars.len() && is_word(chars[j]) {
                    j += 1;
                }
                if j > after && chars[j..].starts_with(&close) {
                    let name: String = chars[after..j].iter().collect();
                    if known_entity(&name) {
                        out.push('&');
                        out.push_str(&name);
                        out.push(';');
                    } else {
                        out.push('#');
                        out.push_str(&name);
                        out.push(';');
                    }
                    i = j + close.len();
                    continue;
                }
            }
            if chars.get(after) == Some(&'°') {
                out.push_str("&#");
                i = after + 1;
                continue;
            }
            out.push('&');
            i = after;
            continue;
        }
        if chars[i..].starts_with(&close) {
            out.push(';');
            i += close.len();
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

struct Prepared {
    text: Vec<char>,
    title: Option<String>,
}

/// a line the front matter may follow: blank, a `%%` comment, or one whole `%%{...}%%`
fn skippable(line: &str) -> bool {
    let t = line.trim_start_matches(|c: char| c != '\n' && is_space(c));
    if t.trim_end().is_empty() {
        return true;
    }
    if !t.starts_with("%%") {
        return false;
    }
    if t.starts_with("%%{") {
        return match t[3..].find("}%%") {
            Some(close) => t[3 + close + 3..].trim().is_empty(),
            None => false,
        };
    }
    true
}

/// front matter: the line where the body starts, and its `title` when it has one
fn front_matter(lines: &[&str]) -> (usize, Option<String>) {
    // the opening fence is on the first line that is not skippable; a line that ends the text is
    // never skipped, since no fence can follow it
    let mut i = 0;
    while i + 1 < lines.len() && skippable(lines[i]) {
        i += 1;
    }
    let line = lines[i];
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    let fence = |l: &str, indent: &str| l.trim_end() == format!("{indent}---");
    if !fence(line, &indent) {
        return (0, None);
    }
    let yaml_start = i + 1;
    // One fence directly after the opener closes an empty block only when no fence follows it;
    // when one does, that one closes and the line after the opener is a YAML document marker.
    let mut closer = None;
    let mut unindented = None;
    for (j, l) in lines.iter().enumerate().skip(yaml_start) {
        if fence(l, &indent) {
            closer = Some(j);
            if j != yaml_start {
                break;
            }
        } else if unindented.is_none() && !indent.is_empty() && fence(l, "") {
            unindented = Some(j);
        }
    }
    if let Some(c) = closer {
        let mut title = None;
        for y in &lines[yaml_start..c] {
            if let Some(rest) = y.trim_start().strip_prefix("title:") {
                let v = rest.trim().trim_matches('"').trim_matches('\'');
                if !v.is_empty() && v != "null" && v != "~" && v != "false" {
                    title = Some(v.to_string());
                }
            }
        }
        return (c + 1, title);
    }
    // an indented opener whose closing `---` has no indent: the block is skipped unread
    if let Some(u) = unindented {
        return (u + 1, None);
    }
    // never closed: nothing is left for the diagram
    (lines.len(), None)
}

fn prepare(src: &str) -> Prepared {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let lines: Vec<&str> = src.split('\n').collect();
    let (body_line, title) = front_matter(&lines);
    let mut text = lines[body_line.min(lines.len())..].join("\n");

    // 1. CRLF and CR read as LF; `="x"` inside a tag becomes `='x'`
    text = text.replace("\r\n", "\n").replace('\r', "\n");
    text = tag_quotes(&text);
    // 2. directives, then whole-line comments
    text = remove_directives(&text);
    text = remove_comments(&text);
    // 3. `style ...:...#...;` loses its last `;`, then `#name;` becomes a placeholder
    text = drop_style_semicolons(&text);
    let text = entities_to_placeholders(&text);
    let mut chars: Vec<char> = text.chars().collect();
    // 4. leading blanks trimmed, a line break appended
    let lead = chars.iter().take_while(|c| is_space(**c)).count();
    chars.drain(..lead);
    chars.push('\n');
    Prepared { text: chars, title }
}

/// `<tag attrs>` with `="x"` read as `='x'`
fn tag_quotes(text: &str) -> String {
    if !text.contains('<') {
        return text.to_string();
    }
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '<' && c.get(i + 1).is_some_and(|ch| is_word(*ch)) {
            let mut j = i + 1;
            while j < c.len() && is_word(c[j]) {
                j += 1;
            }
            // `([^>]*)>`
            if let Some(close) = c[j..].iter().position(|ch| *ch == '>') {
                let attrs: Vec<char> = c[j..j + close].to_vec();
                out.extend(&c[i..j]);
                let mut k = 0;
                while k < attrs.len() {
                    if attrs[k] == '=' && attrs.get(k + 1) == Some(&'"') {
                        if let Some(q) = attrs[k + 2..].iter().position(|ch| *ch == '"') {
                            out.push_str("='");
                            out.extend(&attrs[k + 2..k + 2 + q]);
                            out.push('\'');
                            k += q + 3;
                            continue;
                        }
                    }
                    out.push(attrs[k]);
                    k += 1;
                }
                out.push('>');
                i = j + close + 1;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// `%%{name ... }%%` directives. One needs a word after the `%%{`, and ends at the first `}%%`
/// after it; with none, it takes the word after its name, or else the text up to a line or
/// paragraph separator (U+2028, U+2029) or the end.
fn remove_directives(text: &str) -> String {
    if !text.contains("%%{") {
        return text.to_string();
    }
    let c: Vec<char> = text.chars().collect();
    let find = |pat: &str, from: usize| -> Option<usize> {
        let p: Vec<char> = pat.chars().collect();
        (from..c.len().saturating_sub(p.len() - 1)).find(|&i| c[i..i + p.len()] == p[..])
    };
    let spaces = |mut i: usize| {
        while i < c.len() && is_space(c[i]) {
            i += 1;
        }
        i
    };
    let word_end = |mut i: usize| {
        while i < c.len() && is_word(c[i]) {
            i += 1;
        }
        i
    };
    let mut out = String::new();
    let mut i = 0;
    while let Some(at) = find("%%{", i) {
        out.extend(&c[i..at]);
        let name_start = spaces(at + 3);
        let name_end = word_end(name_start);
        if name_end == name_start {
            // no name: not a directive, the text stays
            out.push_str("%%{");
            i = at + 3;
            continue;
        }
        let mut a = spaces(name_end);
        if c.get(a) == Some(&':') {
            a = spaces(a + 1);
        }
        let end = match find("}%%", at + 3) {
            Some(close) => close + 3,
            None => {
                let mut b = word_end(a);
                if b == a {
                    while b < c.len() && c[b] != '\u{2028}' && c[b] != '\u{2029}' {
                        b += 1;
                    }
                }
                spaces(b)
            }
        };
        i = end;
    }
    out.extend(&c[i.min(c.len())..]);
    out
}

/// `^\s*%%(?!{)[^\n]+\n?` on every line, removed
fn remove_comments(text: &str) -> String {
    if !text.contains("%%") {
        return text.to_string();
    }
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if i == 0 || is_line_end(c[i - 1]) {
            let mut j = i;
            while j < c.len() && is_space(c[j]) {
                j += 1;
            }
            if c.get(j) == Some(&'%') && c.get(j + 1) == Some(&'%') && c.get(j + 2) != Some(&'{') {
                let mut k = j + 2;
                while k < c.len() && c[k] != '\n' {
                    k += 1;
                }
                if k > j + 2 {
                    i = if k < c.len() { k + 1 } else { k };
                    continue;
                }
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// on a line with `style...:<non-blanks>#...;` (and then `classDef...`), the last `;` goes
fn drop_style_semicolons(text: &str) -> String {
    let mut out = String::new();
    let mut line: Vec<char> = vec![];
    let flush = |line: &mut Vec<char>, out: &mut String| {
        for word in ["style", "classDef"] {
            if let Some(m) = style_semicolon(line, word) {
                line.remove(m);
            }
        }
        out.extend(line.drain(..));
    };
    for ch in text.chars() {
        if is_line_end(ch) {
            flush(&mut line, &mut out);
            out.push(ch);
        } else {
            line.push(ch);
        }
    }
    flush(&mut line, &mut out);
    out
}

fn style_semicolon(l: &[char], word: &str) -> Option<usize> {
    let w: Vec<char> = word.chars().collect();
    let last_semi = l.iter().rposition(|c| *c == ';')?;
    let mut k = 0;
    while k + w.len() <= l.len() {
        if l[k..k + w.len()] == w[..] {
            // `.*:` then `\S*#` then `.*;`
            for a in k + w.len()..l.len() {
                if l[a] != ':' {
                    continue;
                }
                let mut h = a + 1;
                while h < l.len() && !is_space(l[h]) {
                    if l[h] == '#' && last_semi > h {
                        return Some(last_semi);
                    }
                    h += 1;
                }
            }
        }
        k += 1;
    }
    None
}

/// `#name;` -> `ﬂ°name¶ß`, `#123;` -> `ﬂ°°123¶ß`
fn entities_to_placeholders(text: &str) -> String {
    if !text.contains('#') {
        return text.to_string();
    }
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '#' {
            let mut j = i + 1;
            while j < c.len() && is_word(c[j]) {
                j += 1;
            }
            if j > i + 1 && c.get(j) == Some(&';') {
                let inner: String = c[i + 1..j].iter().collect();
                let int = inner.trim_start_matches('+').chars().all(|ch| ch.is_ascii_digit()) && !inner.trim_start_matches('+').is_empty();
                out.push_str(if int { PH_OPEN_DIGITS } else { PH_OPEN });
                out.push_str(&inner);
                out.push_str(PH_CLOSE);
                i = j + 1;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum K {
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    DirTb,
    DirBt,
    DirRl,
    DirLr,
    Newline,
    EntityName,
    Word,
    ErDiagram,
    BlockStart,
    BlockStop,
    Brkt,
    Comma,
    StyleSeparator,
    Colon,
    Sqs,
    Sqe,
    Style,
    ClassDef,
    Class,
    Subgraph,
    End,
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
    OnlyOne,
    MdParent,
    DecimalNum,
    EntityOne,
    Num,
    Identifying,
    NonIdentifying,
    UnicodeText,
    Char,
    AttributeKey,
    AttributeWord,
    AttributeComment,
    StyleText,
    Semi,
    Error,
    Eof,
    /// past the last token
    Stream,
}

#[derive(Clone, Debug)]
struct Tok {
    kind: K,
    text: String,
    /// where the token starts in the prepared text
    at: usize,
    /// an `accDescr { ... }` value that was closed by its `}`
    closed: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum S {
    Initial,
    Block,
    BlockBq,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Style,
}

struct Lexer {
    t: Vec<char>,
    n: usize,
    stack: Vec<S>,
    out: Vec<Tok>,
}

impl Lexer {
    fn at(&self, i: usize) -> char {
        self.t.get(i).copied().unwrap_or('\0')
    }

    fn state(&self) -> S {
        *self.stack.last().unwrap_or(&S::Initial)
    }

    fn emit(&mut self, kind: K, from: usize, to: usize) -> usize {
        let text: String = self.t[from..to].iter().collect();
        self.out.push(Tok { kind, text, at: from, closed: false });
        to
    }

    /// `word` at `i`, ignoring ASCII case, and with `\b` after it when it ends in a word char
    fn lit(&self, i: usize, word: &str) -> Option<usize> {
        let mut j = i;
        let mut last = ' ';
        for w in word.chars() {
            if j >= self.n || lower(self.at(j)) != w {
                return None;
            }
            last = w;
            j += 1;
        }
        if is_word(last) && is_word(self.at(j)) {
            return None;
        }
        Some(j)
    }

    /// as `lit`, without the `\b`
    fn raw(&self, i: usize, word: &str) -> Option<usize> {
        let mut j = i;
        for w in word.chars() {
            if j >= self.n || lower(self.at(j)) != w {
                return None;
            }
            j += 1;
        }
        Some(j)
    }

    fn scan_while(&self, mut i: usize, f: impl Fn(char) -> bool) -> usize {
        while i < self.n && f(self.t[i]) {
            i += 1;
        }
        i
    }

    fn run(&mut self) {
        let mut i = 0;
        while i < self.n {
            i = self.step(i);
        }
        let n = self.n;
        match self.state() {
            S::Initial => {
                self.emit(K::Eof, n, n);
            }
            S::AccTitle => {
                self.emit(K::AccTitleValue, n, n);
            }
            S::AccDescr => {
                self.emit(K::AccDescrValue, n, n);
            }
            S::AccDescrMultiline => {
                self.emit(K::AccDescrMultilineValue, n, n);
            }
            _ => {}
        }
    }

    fn step(&mut self, i: usize) -> usize {
        match self.state() {
            S::Initial => self.initial(i),
            S::Block => self.block(i),
            S::BlockBq => {
                if self.at(i) == '`' {
                    self.stack.pop();
                    i + 1
                } else {
                    let e = self.t[i..].iter().position(|c| *c == '`').map_or(self.n, |p| i + p);
                    self.emit(K::AttributeWord, i, e)
                }
            }
            S::AccTitle | S::AccDescr => {
                let kind = if self.state() == S::AccTitle { K::AccTitleValue } else { K::AccDescrValue };
                self.stack.pop();
                let e = self.t[i..].iter().position(|c| *c == '\n').map_or(self.n, |p| i + p);
                self.emit(kind, i, e)
            }
            S::AccDescrMultiline => {
                if self.at(i) == '}' {
                    self.stack.pop();
                    if let Some(last) = self.out.last_mut() {
                        if last.kind == K::AccDescrMultilineValue {
                            last.closed = true;
                        }
                    }
                    i + 1
                } else {
                    let e = self.t[i..].iter().position(|c| *c == '}').map_or(self.n, |p| i + p);
                    self.emit(K::AccDescrMultilineValue, i, e)
                }
            }
            S::Style => self.style(i),
        }
    }

    /// `accTitle\s*:\s*` and friends: the keyword, blanks, the mark, blanks
    fn opener(&self, i: usize, word: &str, mark: char) -> Option<usize> {
        let j = self.raw(i, word)?;
        let j = self.scan_while(j, is_space);
        if self.at(j) == mark { Some(self.scan_while(j + 1, is_space)) } else { None }
    }

    /// `.*direction\s+XX[^\n]*`: the end of the match at `i`
    fn direction(&self, i: usize, d: &str) -> Option<usize> {
        let mut le = i;
        while le < self.n && !is_line_end(self.t[le]) {
            le += 1;
        }
        let mut best = None;
        let mut k = i;
        while k + 9 <= le {
            if lower(self.at(k)) == 'd' && self.raw(k, "direction").is_some() {
                let w = self.scan_while(k + 9, is_space);
                if w > k + 9 {
                    let pair: String = [lower(self.at(w)), lower(self.at(w + 1))].iter().collect();
                    if pair == d {
                        let lf = (w + 2..self.n).find(|&p| self.t[p] == '\n').unwrap_or(self.n);
                        best = Some(lf);
                    }
                }
            }
            k += 1;
        }
        best
    }

    fn initial(&mut self, i: usize) -> usize {
        let c = self.at(i);
        // accTitle: / accDescr: / accDescr {
        if let Some(j) = self.opener(i, "acctitle", ':') {
            self.stack.push(S::AccTitle);
            return self.emit(K::AccTitle, i, j);
        }
        if let Some(j) = self.opener(i, "accdescr", ':') {
            self.stack.push(S::AccDescr);
            return self.emit(K::AccDescr, i, j);
        }
        if let Some(j) = self.opener(i, "accdescr", '{') {
            self.stack.push(S::AccDescrMultiline);
            return j;
        }
        for (d, kind) in [("tb", K::DirTb), ("bt", K::DirBt), ("rl", K::DirRl), ("lr", K::DirLr)] {
            if let Some(j) = self.direction(i, d) {
                return self.emit(kind, i, j);
            }
        }
        if c == ' ' || c == '\t' || c == '\r' {
            return self.scan_while(i, |c| c == ' ' || c == '\t' || c == '\r');
        }
        if c == '\n' {
            let j = self.scan_while(i, |c| c == '\n');
            return self.emit(K::Newline, i, j);
        }
        if c == '"' {
            if let Some(j) = self.entity_name(i) {
                return self.emit(K::EntityName, i, j);
            }
            if let Some(j) = self.quoted(i) {
                return self.emit(K::Word, i, j);
            }
        }
        if let Some(j) = self.lit(i, "erdiagram") {
            return self.emit(K::ErDiagram, i, j);
        }
        if c == '{' {
            self.stack.push(S::Block);
            return self.emit(K::BlockStart, i, i + 1);
        }
        if c == '#' {
            return self.emit(K::Brkt, i, i + 1);
        }
        if c == ',' {
            return self.emit(K::Comma, i, i + 1);
        }
        if self.raw(i, ":::").is_some() {
            return self.emit(K::StyleSeparator, i, i + 3);
        }
        if c == ':' {
            return self.emit(K::Colon, i, i + 1);
        }
        if c == '[' {
            return self.emit(K::Sqs, i, i + 1);
        }
        if c == ']' {
            return self.emit(K::Sqe, i, i + 1);
        }
        if let Some(j) = self.lit(i, "style") {
            self.stack.push(S::Style);
            return self.emit(K::Style, i, j);
        }
        if let Some(j) = self.lit(i, "classdef") {
            self.stack.push(S::Style);
            return self.emit(K::ClassDef, i, j);
        }
        if let Some(j) = self.lit(i, "class") {
            return self.emit(K::Class, i, j);
        }
        if let Some(j) = self.lit(i, "subgraph") {
            return self.emit(K::Subgraph, i, j);
        }
        if let Some(j) = self.lit(i, "end") {
            let j = self.scan_while(j, is_space);
            return self.emit(K::End, i, j);
        }
        let words: [(&str, K); 16] = [
            ("one or zero", K::ZeroOrOne),
            ("one or more", K::OneOrMore),
            ("one or many", K::OneOrMore),
            ("1+", K::OneOrMore),
            ("|o", K::ZeroOrOne),
            ("zero or one", K::ZeroOrOne),
            ("zero or more", K::ZeroOrMore),
            ("zero or many", K::ZeroOrMore),
            ("0+", K::ZeroOrMore),
            ("}o", K::ZeroOrMore),
            ("many(0)", K::ZeroOrMore),
            ("many(1)", K::OneOrMore),
            ("many", K::ZeroOrMore),
            ("}|", K::OneOrMore),
            ("one", K::OnlyOne),
            ("only one", K::OnlyOne),
        ];
        for (w, kind) in words {
            if let Some(j) = self.lit(i, w) {
                return self.emit(kind, i, j);
            }
        }
        if let Some(j) = self.decimal(i) {
            return self.emit(K::DecimalNum, i, j);
        }
        if c == '1' {
            if self.one_before_word(i) || self.one_before_link(i) {
                return self.emit(K::OnlyOne, i, i + 1);
            }
            if let Some(j) = self.lit(i, "1") {
                return self.emit(K::EntityOne, i, j);
            }
        }
        if c.is_ascii_digit() {
            let j = self.scan_while(i, |c| c.is_ascii_digit());
            return self.emit(K::Num, i, j);
        }
        for (w, kind) in [("||", K::OnlyOne), ("o|", K::ZeroOrOne), ("o{", K::ZeroOrMore), ("|{", K::OneOrMore)] {
            if let Some(j) = self.lit(i, w) {
                return self.emit(kind, i, j);
            }
        }
        if lower(c) == 'u' && matches!(self.at(i + 1), '.' | '-' | '|') {
            return self.emit(K::MdParent, i, i + 1);
        }
        for (w, kind) in [("..", K::NonIdentifying), ("--", K::Identifying), ("to", K::Identifying), ("optionally to", K::NonIdentifying), (".-", K::NonIdentifying), ("-.", K::NonIdentifying)] {
            if let Some(j) = self.lit(i, w) {
                return self.emit(kind, i, j);
            }
        }
        let j = self.scan_while(i, is_unicode_text);
        if j > i {
            return self.emit(K::UnicodeText, i, j);
        }
        if !is_line_end(c) {
            return self.emit(K::Char, i, i + 1);
        }
        i + 1
    }

    fn block(&mut self, i: usize) -> usize {
        let c = self.at(i);
        if is_space(c) {
            return self.scan_while(i, is_space);
        }
        let c0 = lower(c);
        if matches!(c0, 'p' | 'f' | 'u') && lower(self.at(i + 1)) == 'k' && !is_word(self.at(i + 2)) {
            return self.emit(K::AttributeKey, i, i + 2);
        }
        if let Some(j) = self.generic(i) {
            return self.emit(K::AttributeWord, i, j);
        }
        if is_attr_start(c) {
            let j = self.scan_while(i + 1, is_attr_part);
            return self.emit(K::AttributeWord, i, j);
        }
        if c == '`' {
            self.stack.push(S::BlockBq);
            return i + 1;
        }
        if c == '"' {
            if let Some(e) = self.quoted(i) {
                return self.emit(K::AttributeComment, i, e);
            }
        }
        if c == '}' {
            self.stack.pop();
            return self.emit(K::BlockStop, i, i + 1);
        }
        self.emit(K::Char, i, i + 1)
    }

    fn style(&mut self, i: usize) -> usize {
        let c = self.at(i);
        if c == '\n' {
            self.stack.pop();
            let j = self.scan_while(i, |c| c == '\n');
            return self.emit(K::Newline, i, j);
        }
        if is_space(c) {
            return self.scan_while(i, is_space);
        }
        match c {
            ':' => return self.emit(K::Colon, i, i + 1),
            ',' => return self.emit(K::Comma, i, i + 1),
            '#' => return self.emit(K::Brkt, i, i + 1),
            _ => {}
        }
        if is_style_text(c) {
            let j = self.scan_while(i + 1, is_style_text);
            return self.emit(K::StyleText, i, j);
        }
        if c == ';' {
            return self.emit(K::Semi, i, i + 1);
        }
        self.emit(K::Error, i, i + 1)
    }

    /// `"[^"%\r\n\v\b\\]+"`
    fn entity_name(&self, i: usize) -> Option<usize> {
        let mut j = i + 1;
        while j < self.n && !matches!(self.t[j], '"' | '%' | '\r' | '\n' | '\u{b}' | '\u{8}' | '\\') {
            j += 1;
        }
        if j > i + 1 && self.at(j) == '"' { Some(j + 1) } else { None }
    }

    /// `"[^"]*"`
    fn quoted(&self, i: usize) -> Option<usize> {
        self.t[i + 1..].iter().position(|c| *c == '"').map(|p| i + 1 + p + 1)
    }

    /// `[0-9]+\.[0-9]+`
    fn decimal(&self, i: usize) -> Option<usize> {
        let j = self.scan_while(i, |c| c.is_ascii_digit());
        if j == i || self.at(j) != '.' || !self.at(j + 1).is_ascii_digit() {
            return None;
        }
        Some(self.scan_while(j + 1, |c| c.is_ascii_digit()))
    }

    /// after the `1` at `i`: `\s+[A-Za-z_"']` or `\s+[0-9]`
    fn one_before_word(&self, i: usize) -> bool {
        let j = self.scan_while(i + 1, is_space);
        if j == i + 1 {
            return false;
        }
        let c = self.at(j);
        is_word(c) || c == '"' || c == '\''
    }

    fn one_before_link(&self, i: usize) -> bool {
        let (a, b) = (self.at(i + 1), self.at(i + 2));
        (a == '-' || a == '.') && (b == '-' || b == '.')
    }

    /// `([^\s]*)[~].*[~]([^\s]*)` at `i`: a block attribute type such as `Map~K,V~`
    fn generic(&self, i: usize) -> Option<usize> {
        let space = self.scan_while(i, |c| !is_space(c));
        let first = self.t[i..].iter().position(|c| *c == '~').map(|p| i + p)?;
        if first >= space {
            return None;
        }
        let line_end = self.scan_while(i, |c| !is_line_end(c));
        let last = self.t[i..line_end].iter().rposition(|c| *c == '~').map(|p| i + p)?;
        if last > first { Some(self.scan_while(last + 1, |c| !is_space(c))) } else { None }
    }
}

fn is_unicode_text(c: char) -> bool {
    c as u32 > 127 || is_word(c) || c == '-' || c == '*' || c == '.'
}

fn is_style_text(c: char) -> bool {
    c as u32 > 127 || is_word(c) || c == '-' || c == '*'
}

fn is_attr_start(c: char) -> bool {
    c as u32 >= 0xc0 || c.is_ascii_alphabetic() || c == '*' || c == '_' || c == '\u{b5}'
}

fn is_attr_part(c: char) -> bool {
    c as u32 >= 0xc0 || c.is_ascii_alphanumeric() || c == '\u{b5}' || "-_[]().,*".contains(c)
}

const ENTITY_NAME: &[K] = &[K::EntityName, K::UnicodeText, K::Num, K::DecimalNum, K::EntityOne];
const CARDINALITY: &[K] = &[K::ZeroOrOne, K::ZeroOrMore, K::OneOrMore, K::OnlyOne, K::MdParent];
const REL_TYPE: &[K] = &[K::Identifying, K::NonIdentifying];
const ROLE: &[K] = &[K::Word, K::EntityName, K::UnicodeText];
const ID: &[K] = &[K::UnicodeText, K::StyleText];
const STYLE_PART: &[K] = &[K::StyleText, K::Num, K::Colon, K::Brkt];
const SEPARATOR: &[K] = &[K::Semi, K::Newline, K::Eof];

fn is_markdown(s: &str) -> bool {
    s.len() >= 4 && s.starts_with("\"`") && s.ends_with("`\"") && !s[2..s.len() - 2].contains('`')
}

type R<T> = Result<T, String>;

enum Item {
    Name(String),
    Dir(String),
}

struct Frame {
    name: Option<String>,
    title: String,
    title_markdown: bool,
    outer_items: Option<Vec<Item>>,
}

struct Name {
    name: String,
    markdown: bool,
}

struct Parser {
    text: Vec<char>,
    toks: Vec<Tok>,
    pos: usize,
    // builder
    entities: Vec<Entity>,
    entity_index: HashMap<String, usize>,
    relationships: Vec<Relationship>,
    classes: Vec<Class>,
    class_index: HashMap<String, usize>,
    subgraphs: Vec<Subgraph>,
    subgraph_by_id: HashMap<String, usize>,
    taken: HashSet<String>,
    direction: String,
    acc_title: String,
    acc_descr: String,
    // parse state
    frames: Vec<Frame>,
    items: Option<Vec<Item>>,
}

impl Parser {
    fn kind(&self) -> K {
        self.toks.get(self.pos).map_or(K::Stream, |t| t.kind)
    }

    fn tok(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn text(&self) -> String {
        decode_placeholders(&self.tok().map(|t| t.text.clone()).unwrap_or_default())
    }

    fn is(&self, kinds: &[K]) -> bool {
        kinds.contains(&self.kind())
    }

    fn at(&self, k: K) -> bool {
        self.kind() == k
    }

    fn next(&mut self) {
        self.pos += 1;
    }

    fn fail<T>(&self, want: &str) -> R<T> {
        let found = match self.kind() {
            K::Stream | K::Eof => "the end of the text".to_string(),
            K::Newline => "a line break".to_string(),
            _ => format!("`{}`", self.text().trim()),
        };
        Err(format!("expected {want}, found {found}{}", self.near()))
    }

    /// ` (in: <the line>)`, for an error at the current token
    fn near(&self) -> String {
        let at = self.tok().map_or(self.text.len(), |t| t.at).min(self.text.len());
        let start = self.text[..at].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
        let end = self.text[at..].iter().position(|c| *c == '\n').map_or(self.text.len(), |p| at + p);
        let line: String = self.text[start..end].iter().collect();
        let line = line.trim();
        if line.is_empty() { String::new() } else { format!(" (in: {})", line.chars().take(60).collect::<String>()) }
    }

    fn take(&mut self, kinds: &[K], want: &str) -> R<Name> {
        if !self.is(kinds) {
            return self.fail(want);
        }
        let n = Name { name: self.text(), markdown: false };
        self.next();
        Ok(n)
    }

    /// a `.` token that jison returned as the character itself (`?`, `,` in a block)
    fn ch(&mut self, c: &str) -> bool {
        if self.kind() != K::Char || self.text() != c {
            return false;
        }
        self.next();
        true
    }

    fn push_item(&mut self, item: Item) {
        if let Some(items) = &mut self.items {
            items.push(item);
        }
    }

    fn add_entity(&mut self, name: &str, alias: &str, name_md: bool, alias_md: bool) {
        match self.entity_index.get(name) {
            None => {
                self.entities.push(Entity {
                    name: name.to_string(),
                    name_markdown: name_md.then_some(true),
                    alias: alias.to_string(),
                    alias_markdown: (!alias.is_empty() && alias_md).then_some(true),
                    attributes: vec![],
                    classes: vec![],
                    styles: vec![],
                });
                self.entity_index.insert(name.to_string(), self.entities.len() - 1);
            }
            Some(&i) => {
                let e = &mut self.entities[i];
                if e.alias.is_empty() && !alias.is_empty() {
                    e.alias = alias.to_string();
                    if alias_md {
                        e.alias_markdown = Some(true);
                    }
                }
            }
        }
    }

    fn set_class(&mut self, ids: &[String], classes: &[String]) {
        for id in ids {
            if let Some(&i) = self.entity_index.get(id) {
                self.entities[i].classes.extend(classes.iter().cloned());
            }
            if let Some(&i) = self.subgraph_by_id.get(id) {
                self.subgraphs[i].classes.extend(classes.iter().cloned());
            }
        }
    }

    fn add_css_styles(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            if let Some(&i) = self.entity_index.get(id) {
                self.entities[i].styles.extend(styles.iter().cloned());
            }
            if let Some(&i) = self.subgraph_by_id.get(id) {
                self.subgraphs[i].styles.extend(styles.iter().cloned());
            }
        }
    }

    fn add_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let i = match self.class_index.get(id) {
                Some(&i) => i,
                None => {
                    self.classes.push(Class { name: id.clone(), styles: vec![], text_styles: vec![] });
                    self.class_index.insert(id.clone(), self.classes.len() - 1);
                    self.classes.len() - 1
                }
            };
            for s in styles {
                if s.contains("color") {
                    self.classes[i].text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                self.classes[i].styles.push(s.clone());
            }
        }
    }

    fn parse_all(&mut self) -> R<()> {
        self.take(&[K::ErDiagram], "`erDiagram`")?;
        self.document()
    }

    fn document(&mut self) -> R<()> {
        let mut ended = false;
        loop {
            match self.kind() {
                K::Stream => break,
                K::Newline => self.next(),
                K::Eof => {
                    ended = true;
                    self.next();
                }
                K::End => {
                    if self.frames.is_empty() {
                        return Err(format!("`end` without a `subgraph`{}", self.near()));
                    }
                    self.close_subgraph();
                    self.next();
                }
                _ => self.stmt()?,
            }
        }
        if let Some(f) = self.frames.last() {
            if f.name.is_some() {
                return Err("unclosed subgraph: it has no `end`".into());
            }
        }
        if !ended {
            return Err("unexpected end of the text".into());
        }
        Ok(())
    }

    fn stmt(&mut self) -> R<()> {
        let k = self.kind();
        if self.is(ENTITY_NAME) {
            return self.entity_statement();
        }
        match k {
            K::AccTitle | K::AccDescr => return self.accessible(k),
            K::AccDescrMultilineValue => {
                let tok = self.tok().cloned().unwrap();
                if tok.text.is_empty() && self.pos + 1 == self.toks.len() {
                    self.next();
                    return Ok(());
                }
                if !tok.closed {
                    return Err("unclosed `accDescr {`: it has no closing `}`".into());
                }
                let v = decode_placeholders(tok.text.trim());
                self.next();
                self.acc_descr = collapse_indent(&v);
                self.push_item(Item::Name(v));
                return Ok(());
            }
            K::DirTb | K::DirBt | K::DirRl | K::DirLr => {
                let dir = match k {
                    K::DirTb => "TB",
                    K::DirBt => "BT",
                    K::DirRl => "RL",
                    _ => "LR",
                }
                .to_string();
                self.next();
                if self.frames.is_empty() {
                    self.direction = dir;
                } else {
                    self.push_item(Item::Dir(dir));
                }
                return Ok(());
            }
            K::Style | K::ClassDef => return self.style_statement(k),
            K::Class => return self.class_statement(),
            K::Subgraph => return self.open_subgraph(),
            _ => {}
        }
        self.fail("an entity name or a statement")
    }

    fn accessible(&mut self, k: K) -> R<()> {
        self.next();
        let value_kind = if k == K::AccTitle { K::AccTitleValue } else { K::AccDescrValue };
        let value = self.take(&[value_kind], "the text")?;
        let v = value.name.trim().to_string();
        if k == K::AccTitle {
            self.acc_title = v.trim_start().to_string();
        } else {
            self.acc_descr = collapse_indent(&v);
        }
        self.push_item(Item::Name(v));
        Ok(())
    }

    fn entity_name(&mut self) -> R<Name> {
        let kind = self.kind();
        let mut n = self.take(ENTITY_NAME, "an entity name")?;
        if kind == K::EntityName {
            n.markdown = is_markdown(&n.name);
            n.name = n.name.replace('"', "");
        }
        Ok(n)
    }

    fn id_list(&mut self) -> R<Vec<String>> {
        let mut out = vec![self.take(ID, "a name")?.name];
        while self.at(K::Comma) {
            self.next();
            out.push(self.take(ID, "a name")?.name);
        }
        Ok(out)
    }

    fn entity_statement(&mut self) -> R<()> {
        let a = self.entity_name()?;
        if self.at(K::Sqs) {
            self.next();
            let alias = self.entity_name()?;
            self.take(&[K::Sqe], "`]`")?;
            let mut classes = None;
            if self.at(K::StyleSeparator) {
                self.next();
                classes = Some(self.id_list()?);
            }
            let attributes = if self.at(K::BlockStart) { Some(self.attributes()?) } else { None };
            return self.end_entity(&a, &alias.name, alias.markdown, attributes, classes);
        }
        let mut classes_a = None;
        if self.at(K::StyleSeparator) {
            self.next();
            classes_a = Some(self.id_list()?);
        }
        if self.is(CARDINALITY) {
            return self.relationship(a, classes_a);
        }
        let attributes = if self.at(K::BlockStart) { Some(self.attributes()?) } else { None };
        self.end_entity(&a, "", false, attributes, classes_a)
    }

    fn end_entity(&mut self, a: &Name, alias: &str, alias_md: bool, attributes: Option<Vec<Attribute>>, classes: Option<Vec<String>>) -> R<()> {
        self.add_entity(&a.name, alias, a.markdown, alias_md);
        if let Some(attrs) = attributes {
            if let Some(&i) = self.entity_index.get(&a.name) {
                self.entities[i].attributes.extend(attrs);
            }
        }
        if let Some(c) = classes {
            self.set_class(&[a.name.clone()], &c);
        }
        self.push_item(Item::Name(a.name.clone()));
        Ok(())
    }

    fn cardinality(&mut self) -> R<Cardinality> {
        let c = match self.kind() {
            K::ZeroOrOne => Cardinality::ZeroOrOne,
            K::ZeroOrMore => Cardinality::ZeroOrMore,
            K::OneOrMore => Cardinality::OneOrMore,
            K::OnlyOne => Cardinality::OnlyOne,
            K::MdParent => Cardinality::MdParent,
            _ => return self.fail("a cardinality such as `||` or `o{`"),
        };
        self.next();
        Ok(c)
    }

    fn relationship(&mut self, a: Name, classes_a: Option<Vec<String>>) -> R<()> {
        let card_a = self.cardinality()?;
        let identifying = self.kind() == K::Identifying;
        self.take(REL_TYPE, "a line such as `--` or `..`")?;
        let card_b = self.cardinality()?;
        let b = self.entity_name()?;
        let mut classes_b = None;
        if self.at(K::StyleSeparator) {
            self.next();
            classes_b = Some(self.id_list()?);
        }
        self.take(&[K::Colon], "`:` and a label")?;
        let role_kind = self.kind();
        let role = self.take(ROLE, "a label")?;
        let label = if role_kind == K::UnicodeText { role.name.clone() } else { role.name.replace('"', "") };
        self.add_entity(&a.name, "", a.markdown, false);
        self.add_entity(&b.name, "", b.markdown, false);
        self.relationships.push(Relationship {
            from: End { name: a.name.clone(), subgraph: self.subgraph_by_id.contains_key(&a.name), cardinality: card_a },
            to: End { name: b.name.clone(), subgraph: self.subgraph_by_id.contains_key(&b.name), cardinality: card_b },
            identifying,
            label,
            label_markdown: is_markdown(&role.name).then_some(true),
        });
        if let Some(c) = classes_a {
            self.set_class(&[a.name.clone()], &c);
        }
        if let Some(c) = classes_b {
            self.set_class(&[b.name.clone()], &c);
        }
        self.push_item(Item::Name(a.name));
        self.push_item(Item::Name(b.name));
        Ok(())
    }

    fn attributes(&mut self) -> R<Vec<Attribute>> {
        self.take(&[K::BlockStart], "`{`")?;
        let mut out = vec![];
        while !self.at(K::BlockStop) {
            if !self.at(K::AttributeWord) {
                return self.fail("an attribute type or name, or `}`");
            }
            let mut ty = self.take(&[K::AttributeWord], "an attribute type")?.name;
            if self.ch("?") {
                ty.push('?');
            }
            let name = self.take(&[K::AttributeWord], "an attribute name")?.name;
            let mut keys = vec![];
            if self.at(K::AttributeKey) {
                keys.push(self.take(&[K::AttributeKey], "a key")?.name);
                while self.ch(",") {
                    keys.push(self.take(&[K::AttributeKey], "a key such as `PK`")?.name);
                }
            }
            if !keys.is_empty() && self.at(K::AttributeKey) {
                return self.fail("`,` between keys");
            }
            let mut comment = String::new();
            let mut comment_markdown = None;
            if self.at(K::AttributeComment) {
                let c = self.take(&[K::AttributeComment], "a comment")?;
                comment = c.name.replace('"', "");
                comment_markdown = is_markdown(&c.name).then_some(true);
            }
            out.push(Attribute { r#type: ty, name, keys, comment, comment_markdown });
        }
        self.take(&[K::BlockStop], "`}`")?;
        Ok(out)
    }

    fn style_part(&mut self) -> R<String> {
        let mut s = self.take(STYLE_PART, "a style such as `fill:#f9f`")?.name;
        while self.is(STYLE_PART) {
            s.push_str(&self.take(STYLE_PART, "a style")?.name);
        }
        Ok(s)
    }

    fn style_statement(&mut self, k: K) -> R<()> {
        let word = self.text();
        self.next();
        let ids = self.id_list()?;
        let mut styles = vec![self.style_part()?];
        while self.at(K::Comma) {
            self.next();
            styles.push(self.style_part()?);
        }
        self.take(SEPARATOR, "a line break or `;`")?;
        if k == K::Style {
            self.add_css_styles(&ids, &styles);
        } else {
            self.add_class(&ids, &styles);
        }
        self.push_item(Item::Name(word));
        Ok(())
    }

    fn class_statement(&mut self) -> R<()> {
        let word = self.text();
        self.next();
        let ids = self.id_list()?;
        let classes = self.id_list()?;
        self.set_class(&ids, &classes);
        self.push_item(Item::Name(word));
        Ok(())
    }

    fn open_subgraph(&mut self) -> R<()> {
        self.next();
        let id = self.entity_name()?;
        let name = id.name.trim().to_string();
        let mut title = id.name.clone();
        let mut title_markdown = id.markdown;
        if self.at(K::Sqs) {
            self.next();
            let mut parts = vec![self.entity_name()?];
            while self.is(ENTITY_NAME) {
                parts.push(self.entity_name()?);
            }
            self.take(&[K::Sqe], "`]`")?;
            title = parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" ");
            title_markdown = parts.len() == 1 && parts[0].markdown;
        }
        self.take(SEPARATOR, "a line break or `;`")?;
        let outer = self.items.take();
        self.frames.push(Frame { name: Some(name), title, title_markdown, outer_items: outer });
        self.items = Some(vec![]);
        Ok(())
    }

    fn close_subgraph(&mut self) {
        let f = self.frames.pop().expect("a frame");
        let items = self.items.take().unwrap_or_default();
        self.items = f.outer_items;
        let Some(name) = f.name else { return };
        let mut seen = HashSet::new();
        let mut members = vec![];
        let mut direction = None;
        for item in &items {
            match item {
                Item::Dir(d) => direction = Some(d.clone()),
                Item::Name(raw) => {
                    let t = raw.trim();
                    if t.is_empty() || !seen.insert(t.to_string()) {
                        continue;
                    }
                    if !self.taken.contains(raw) {
                        members.push(raw.clone());
                    }
                }
            }
        }
        for m in &members {
            self.taken.insert(m.clone());
        }
        self.subgraphs.push(Subgraph {
            name: name.clone(),
            title: f.title.trim().to_string(),
            title_markdown: f.title_markdown.then_some(true),
            members,
            direction,
            classes: vec![],
            styles: vec![],
        });
        self.subgraph_by_id.insert(name.clone(), self.subgraphs.len() - 1);
        self.push_item(Item::Name(name));
    }
}

fn collapse_indent(s: &str) -> String {
    // `/\n\s+/g` -> `\n`
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        out.push(c[i]);
        if c[i] == '\n' {
            i += 1;
            while i < c.len() && is_space(c[i]) {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

/// Parse a Mermaid `erDiagram`. The error says what was expected and what was found.
pub fn parse(src: &str) -> Result<Document, String> {
    let prepared = prepare(src);
    let mut lexer = Lexer { n: prepared.text.len(), t: prepared.text.clone(), stack: vec![S::Initial], out: vec![] };
    lexer.run();
    let mut p = Parser {
        text: prepared.text,
        toks: lexer.out,
        pos: 0,
        entities: vec![],
        entity_index: HashMap::new(),
        relationships: vec![],
        classes: vec![],
        class_index: HashMap::new(),
        subgraphs: vec![],
        subgraph_by_id: HashMap::new(),
        taken: HashSet::new(),
        direction: "TB".into(),
        acc_title: String::new(),
        acc_descr: String::new(),
        frames: vec![],
        items: None,
    };
    p.parse_all()?;
    let ids: HashSet<&String> = p.subgraphs.iter().map(|s| &s.name).collect();
    let entities: Vec<Entity> = p.entities.iter().filter(|e| !ids.contains(&e.name)).cloned().collect();
    let known = |m: &String| p.entity_index.contains_key(m) || ids.contains(m);
    let subgraphs = p.subgraphs.iter().map(|s| Subgraph { members: s.members.iter().filter(|m| known(m)).cloned().collect(), ..s.clone() }).collect();
    Ok(Document {
        direction: p.direction.clone(),
        entities,
        relationships: p.relationships.clone(),
        subgraphs,
        classes: p.classes.clone(),
        title: prepared.title,
        acc_title: p.acc_title.clone(),
        acc_descr: p.acc_descr.clone(),
    })
}
