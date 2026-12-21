//! The YAML diagram's parser: Mermaid 13's `parseYamlDiagram`. The header and the statements
//! before the body are read as the JSON diagram reads its statements; the body is one YAML
//! document, sliced out of the text as `yaml.ts` does (a `---` separator, a closing `...`, one
//! indent for the whole body), read by [`super::reader`] and turned into the model by `build`.
//! A diagram with any error is rejected, as Mermaid rejects it.

use std::collections::HashMap;

use super::lex::preamble;
use super::model::*;
use super::reader::{self, Kind, Scalar, Style, Tree};
use crate::shared::prep;
use crate::shared::yaml;
use crate::jsondiagram::lex::{K, Tok};
use crate::jsondiagram::parse::{acc_descr_value, class_name_ok, fold_view, list_end, one_line};
use crate::jsondiagram::model::{ROOT_PATH, index_path, key_path, read_path};

type R<T> = Result<T, String>;

fn fail<T>(m: &str) -> R<T> {
    Err(format!("Invalid YAML: {m}."))
}

/// Mermaid's default limit on the length of a diagram's text, in UTF-16 units
const MAX_TEXT: usize = 50_000;

/// Parse a Mermaid `yaml` diagram.
pub fn parse(src: &str) -> R<Document> {
    if src.len() > MAX_TEXT {
        let n = src.encode_utf16().count();
        if n > MAX_TEXT {
            return Err(format!("The diagram text is {n} characters long, over the limit of {MAX_TEXT}."));
        }
    }
    parse_unlimited(src)
}

/// [`parse`] without the limit on the text's length
pub(crate) fn parse_unlimited(src: &str) -> R<Document> {
    let (body_start, title, _, _) = prep::front_matter(src)?;
    // every `%%{...}%%` directive of the body
    let mut directives: HashMap<usize, usize> = HashMap::new();
    let mut at = body_start;
    while let Some(p) = src[at..].find("%%{") {
        let open = at + p;
        match prep::directive_end(src, open) {
            Some(end) => {
                directives.insert(open, end);
                at = end;
            }
            None => at = open + 3,
        }
    }
    let start = diagram_start(src, body_start, &directives);
    if !detect(src, start, &directives) {
        return Err("No diagram type detected: a yaml diagram starts with `yaml` or `yaml-beta`.".into());
    }
    let header = scan_header(src, start, &directives)?;
    let (toks, body_at) = preamble(src, body_start, &directives, Some(header));
    let mut p = Statements::new(src, &toks);
    p.header_and_statements(body_at)?;
    let root = body(src, body_at, true)?;
    Ok(p.model(root, title))
}

/// where the diagram's keyword is: after the front matter, directives and `%%` comments
fn diagram_start(src: &str, body_start: usize, directives: &HashMap<usize, usize>) -> usize {
    let skip_trivia = |mut i: usize| -> usize {
        loop {
            i = prep::spaces(src, i);
            if !src[i..].starts_with("%%") || (src[i..].starts_with("%%{") && directives.contains_key(&i)) {
                return i;
            }
            match src[i..].find('\n') {
                Some(p) => i += p,
                None => return src.len(),
            }
        }
    };
    let mut i = skip_trivia(body_start);
    let mut ds: Vec<(usize, usize)> = directives.iter().map(|(&s, &e)| (s, e)).collect();
    ds.sort_unstable();
    for (s, e) in ds {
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

/// Mermaid's detector, `^\s*yaml(?:-beta)?(?![\w-])`, tried on the text from where the diagram
/// starts and, when that holds a `%%`, on the same text with its directives and `%%` comments cut
/// (`firstPartyDetects`)
fn detect(src: &str, start: usize, directives: &HashMap<usize, usize>) -> bool {
    let test = |t: &str| {
        let rest = &t[prep::spaces(t, 0)..];
        let wordish = |s: &str| s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        (rest.starts_with("yaml-beta") && !wordish(&rest[9..])) || (rest.starts_with("yaml") && !wordish(&rest[4..]))
    };
    let body = &src[start..];
    test(body) || (body.contains("%%") && test(&detect_text(src, start, directives)))
}

/// the text from `start` with directives removed by their ranges and each `%%` comment cut from
/// its line, a comment on the last line (with no line break after it) kept (`detectText`)
fn detect_text(src: &str, start: usize, directives: &HashMap<usize, usize>) -> String {
    let mut ds: Vec<(usize, usize)> = directives.iter().map(|(&s, &e)| (s, e)).collect();
    ds.sort_unstable();
    let mut text = String::new();
    let mut at = start;
    for (s, e) in ds {
        if e <= at {
            continue;
        }
        text.push_str(&src[at..s.max(at)]);
        at = e;
    }
    text.push_str(&src[at..]);
    let mut out = String::new();
    let mut from = 0;
    let mut search = 0;
    while let Some(p) = text[search..].find("%%") {
        let c = search + p;
        let Some(eol) = text[c..].find('\n').map(|x| c + x) else { break };
        let line = text[..c].rfind('\n').map_or(0, |x| x + 1);
        out.push_str(&text[from..line]);
        out.push_str(text[line..c].trim_end_matches(yaml::is_js_space));
        from = eol;
        search = from;
    }
    if from == 0 {
        text
    } else {
        out.push_str(&text[from..]);
        out
    }
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// the header as the parser reads it: the word to a blank, a line break or `%%` (a directive
/// in it is skipped), alone on its line
fn scan_header(src: &str, start: usize, directives: &HashMap<usize, usize>) -> R<(usize, usize)> {
    let skip_dirs = |mut p: usize| {
        while let Some(&e) = directives.get(&p) {
            p = e;
        }
        p
    };
    let (mut pos, mut end) = (start, start);
    let mut word = String::new();
    while pos < src.len() {
        let next = skip_dirs(pos);
        if next != pos {
            pos = next;
            continue;
        }
        let c = src[pos..].chars().next().unwrap();
        if is_blank(c) || c == '\n' || c == '\r' || src[pos..].starts_with("%%") {
            break;
        }
        word.push(c);
        pos += c.len_utf8();
        end = pos;
    }
    let mut tail = pos;
    while tail < src.len() {
        let next = skip_dirs(tail);
        if next != tail {
            tail = next;
            continue;
        }
        if !is_blank(src[tail..].chars().next().unwrap()) {
            break;
        }
        tail += 1;
    }
    if word != "yaml" && word != "yaml-beta" {
        return fail("expected `yaml` or `yaml-beta`");
    }
    let c = src[tail..].chars().next();
    if c.is_some_and(|c| c != '\n' && c != '\r') && !src[tail..].starts_with("%%") {
        return fail("the header stands alone on its line; start the YAML document on the next line");
    }
    Ok((start, end))
}

#[derive(Default)]
struct Styles {
    defs: Vec<(String, Vec<String>)>,
    named: Vec<Named>,
    folds: Vec<(String, bool)>,
}

struct Named {
    path: String,
    class: Option<String>,
    styles: Vec<String>,
}

struct Statements<'a> {
    src: &'a str,
    toks: &'a [Tok],
    i: usize,
    st: Styles,
    direction: &'static str,
    acc_title: String,
    acc_descr: String,
}

impl<'a> Statements<'a> {
    fn new(src: &'a str, toks: &'a [Tok]) -> Self {
        Statements { src, toks, i: 0, st: Styles::default(), direction: "LR", acc_title: String::new(), acc_descr: String::new() }
    }

    fn k(&self) -> K {
        self.toks[self.i].k
    }

    fn text(&self) -> &'a str {
        let t = self.toks[self.i];
        &self.src[t.s..t.e]
    }

    fn eat(&mut self, k: K) -> bool {
        if self.k() == k {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expected<T>(&self, what: &str) -> R<T> {
        fail(&format!("expected {what}"))
    }

    /// the line break or the end of the text after a statement
    fn line_end(&self) -> R<()> {
        if matches!(self.k(), K::Newline | K::Eof) {
            Ok(())
        } else {
            self.expected("the end of the line after the statement")
        }
    }

    fn header_and_statements(&mut self, stop_at: usize) -> R<()> {
        while self.eat(K::Newline) {}
        if self.k() == K::Header {
            self.i += 1;
        }
        self.line_end()?;
        if self.eat(K::Newline) {
            loop {
                while self.eat(K::Newline) {}
                if self.k() == K::Eof || self.toks[self.i].s >= stop_at {
                    return Ok(());
                }
                if !self.statement()? {
                    return self.expected("a statement");
                }
                self.line_end()?;
                if !self.eat(K::Newline) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    fn statement(&mut self) -> R<bool> {
        match self.k() {
            K::Direction => self.direction_statement()?,
            K::ClassDef | K::Class | K::Style => self.style_statement()?,
            K::FoldPath => self.fold_statement()?,
            K::AccTitle | K::AccDescr => self.accessibility_statement()?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn accessibility_statement(&mut self) -> R<()> {
        let title = self.k() == K::AccTitle;
        let image = self.text();
        if !title && !image.ends_with('}') && image["accDescr".len()..].trim_start_matches([' ', '\t']).starts_with('{') {
            return fail("the `accDescr {` has no closing `}`");
        }
        self.i += 1;
        if title {
            let at = image.find("accTitle").unwrap();
            let from = image[at..].find(':').map_or(0, |p| at + p) + 1;
            self.acc_title = one_line(&image[from..]);
        } else {
            self.acc_descr = acc_descr_value(image);
        }
        Ok(())
    }

    fn direction_statement(&mut self) -> R<()> {
        self.i += 1;
        if self.k() != K::DirectionValue {
            return self.expected("`TB`, `TD`, `BT`, `LR` or `RL` after `direction`");
        }
        self.direction = match self.text() {
            "TD" | "TB" => "TB",
            "BT" => "BT",
            "RL" => "RL",
            _ => "LR",
        };
        self.i += 1;
        Ok(())
    }

    fn fold_statement(&mut self) -> R<()> {
        let Some(path) = read_path(self.text()) else { return fail("this is not a path") };
        self.i += 1;
        let Some(view) = fold_view(self.text()) else {
            return fail("`@{ ... }` in a YAML diagram takes only `view: collapsed` or `view: expanded`, which fold or open a subtree");
        };
        self.i += 1;
        self.st.folds.push((path, view));
        Ok(())
    }

    fn style_statement(&mut self) -> R<()> {
        let kind = self.k();
        self.i += 1;
        if kind == K::ClassDef {
            let names = self.class_names(K::ClassNames)?;
            let styles = self.style_list()?;
            for name in names {
                match self.st.defs.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, l)) => l.extend(styles.iter().cloned()),
                    None => self.st.defs.push((name, styles.clone())),
                }
            }
            return Ok(());
        }
        let paths = self.paths(if kind == K::Class { K::Paths } else { K::Path })?;
        if kind == K::Class {
            let class = self.class_names(K::ClassName)?.remove(0);
            for path in paths {
                self.st.named.push(Named { path, class: Some(class.clone()), styles: Vec::new() });
            }
        } else {
            let styles = self.style_list()?;
            for path in paths {
                self.st.named.push(Named { path, class: None, styles: styles.clone() });
            }
        }
        Ok(())
    }

    fn class_names(&mut self, kind: K) -> R<Vec<String>> {
        if self.k() != kind {
            return self.expected("a class name");
        }
        let t = self.text();
        let names: Vec<String> = if kind == K::ClassName { vec![t.to_string()] } else { t.split(',').map(String::from).collect() };
        for n in &names {
            if !class_name_ok(n) {
                return fail(&format!("`{n}` is not a class name"));
            }
        }
        self.i += 1;
        Ok(names)
    }

    fn paths(&mut self, kind: K) -> R<Vec<String>> {
        if self.k() != kind {
            return self.expected("a path");
        }
        let token = self.text();
        let mut out = Vec::new();
        let mut from = 0;
        while from <= token.len() {
            let end = if kind == K::Paths { list_end(token, from) } else { token.len() };
            if kind == K::Path && list_end(token, from) < token.len() {
                return fail("`style` names one path; use `class` and a `classDef` for several");
            }
            let Some(path) = read_path(&token[from..end]) else { return fail("this is not a path") };
            out.push(path);
            from = end + 1;
        }
        self.i += 1;
        Ok(out)
    }

    fn style_list(&mut self) -> R<Vec<String>> {
        if self.k() != K::Styles {
            return self.expected("the styles, such as `fill:#f96,stroke:#333`");
        }
        let styles = self.text().split(',').map(|s| s.trim_matches(yaml::is_js_space).to_string()).collect();
        self.i += 1;
        Ok(styles)
    }

    fn model(self, root: Value, title: Option<String>) -> Document {
        let st = self.st;
        // each path names the value whose path it is, the first of a repeated key
        let mut by_path: HashMap<&str, &Value> = HashMap::new();
        fn visit<'v>(v: &'v Value, out: &mut HashMap<&'v str, &'v Value>) {
            out.entry(v.path()).or_insert(v);
            match v {
                Value::Object { members, .. } => {
                    // a repeated key's later values, and all under them, are named by no path
                    let mut seen = std::collections::HashSet::new();
                    for m in members {
                        if seen.insert(m.key.as_str()) {
                            visit(&m.value, out);
                        }
                    }
                }
                Value::Array { items, .. } => items.iter().for_each(|i| visit(i, out)),
                _ => {}
            }
        }
        visit(&root, &mut by_path);
        let mut styled: Vec<Styled> = Vec::new();
        for n in &st.named {
            let Some(v) = by_path.get(n.path.as_str()) else { continue };
            let ast = v.ast();
            let at = match styled.iter().position(|s| s.ast == ast) {
                Some(p) => p,
                None => {
                    styled.push(Styled { ast: ast.to_string(), classes: vec![], styles: vec![] });
                    styled.len() - 1
                }
            };
            if let Some(c) = &n.class {
                styled[at].classes.push(c.clone());
            }
            styled[at].styles.extend(n.styles.iter().cloned());
        }
        // the view of each folded or opened value: the last statement wins, the order of first naming
        let mut views: Vec<(String, bool)> = Vec::new();
        for (path, collapsed) in &st.folds {
            if *collapsed && path == ROOT_PATH {
                continue;
            }
            let Some(v) = by_path.get(path.as_str()) else { continue };
            if !v.nested() {
                continue;
            }
            let ast = v.ast().to_string();
            match views.iter_mut().find(|(a, _)| *a == ast) {
                Some(e) => e.1 = *collapsed,
                None => views.push((ast, *collapsed)),
            }
        }
        let pick = |c: bool| views.iter().filter(|(_, v)| *v == c).map(|(a, _)| a.clone()).collect();
        let (folded, expanded) = (pick(true), pick(false));
        Document {
            root: Some(root),
            title,
            direction: self.direction,
            class_defs: st.defs.into_iter().map(|(name, styles)| ClassDef { name, styles }).collect(),
            styled,
            folded,
            expanded,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
        }
    }
}

struct Line {
    start: usize,
    end: usize,
}

/// the lines of `src[from..]`, as `collectLines` cuts them: a last line with no line break after
/// it is dropped, a text that ends in a line break has no empty last line
fn collect_lines(src: &str, from: usize) -> Vec<Line> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut pos = from;
    while pos < b.len() {
        let end = crate::jsondiagram::lex::line_end(b, pos);
        out.push(Line { start: pos, end });
        let nl = crate::jsondiagram::lex::newline_at(b, end);
        if nl == 0 {
            break;
        }
        pos = end + nl;
    }
    out
}

fn trimmed<'s>(src: &'s str, l: &Line) -> &'s str {
    src[l.start..l.end].trim_matches(yaml::is_js_space)
}

fn next_content_line(src: &str, lines: &[Line], from: usize) -> Option<usize> {
    (from..lines.len()).find(|&i| {
        let t = trimmed(src, &lines[i]);
        !t.is_empty() && !t.starts_with('#')
    })
}

fn leading_spaces(s: &str) -> &str {
    &s[..s.bytes().take_while(|c| *c == b' ').count()]
}

fn unindent<'s>(text: &'s str, indent: &str) -> &'s str {
    if !indent.is_empty() && text.starts_with(indent) { &text[indent.len()..] } else { text }
}

/// `^---(?:\s|$)`
fn doc_start(t: &str) -> bool {
    t.strip_prefix("---").is_some_and(|r| r.chars().next().is_none_or(yaml::is_js_space))
}

/// `^\.\.\.(?:\s|$)`
fn doc_end(t: &str) -> bool {
    t.strip_prefix("...").is_some_and(|r| r.chars().next().is_none_or(yaml::is_js_space))
}

/// `^---(?:\s+(?:#.*)?)?$` and the same for `...`: the marker alone on its line
fn standalone(t: &str, marker: &str) -> bool {
    let Some(r) = t.strip_prefix(marker) else { return false };
    if r.is_empty() {
        return true;
    }
    // `\s+` then a comment or nothing; `.` does not match a line terminator
    let rest = r.trim_start_matches(yaml::is_js_space);
    if rest.len() == r.len() {
        return false;
    }
    rest.is_empty() || (rest.starts_with('#') && !rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
}

enum Marker {
    Empty,
    Stop(usize),
}

/// a marker line inside the body: `Err` is an error of the diagram, `Ok(Some)` ends or empties
/// the body
fn check_marker(src: &str, lines: &[Line], i: usize, content_idx: usize, indent: &str) -> R<Option<Marker>> {
    let line = &lines[i];
    let text = unindent(&src[line.start..line.end], indent);
    if doc_start(text) {
        return fail("a YAML diagram holds a single document");
    }
    if !doc_end(text) {
        return Ok(None);
    }
    if !standalone(text, "...") {
        return fail("unexpected content after `...`");
    }
    let after = next_content_line(src, lines, i + 1);
    if after.is_some() {
        return fail("a YAML diagram holds a single document");
    }
    if i == content_idx {
        return Ok(Some(Marker::Empty));
    }
    Ok(Some(Marker::Stop(line.start)))
}

/// the part of the text after the statements that is the YAML document: its start, end and indent
fn slice_body(src: &str, from: usize) -> R<(usize, usize, String)> {
    let empty = || fail("expected a YAML value, got the end of the text");
    let lines = collect_lines(src, from);
    let Some(first_idx) = next_content_line(src, &lines, 0) else { return empty() };
    let marker_indent = leading_spaces(&src[lines[first_idx].start..lines[first_idx].end]).to_string();
    let first_text = unindent(&src[lines[first_idx].start..lines[first_idx].end], &marker_indent);
    let content_idx;
    if standalone(first_text, "---") {
        match next_content_line(src, &lines, first_idx + 1) {
            None => return empty(),
            Some(c) => content_idx = c,
        }
    } else if doc_start(first_text) {
        return fail("start the YAML document on the next line after `---`");
    } else if standalone(first_text, "...") {
        if next_content_line(src, &lines, first_idx + 1).is_some() {
            return fail("a YAML diagram holds a single document");
        }
        return empty();
    } else if doc_end(first_text) {
        return fail("unexpected content after `...`");
    } else {
        content_idx = first_idx;
    }
    let indent = leading_spaces(&src[lines[content_idx].start..lines[content_idx].end]).to_string();
    let mut end = src.len();
    for i in content_idx..lines.len() {
        let line = &lines[i];
        let text = &src[line.start..line.end];
        let t = trimmed(src, line);
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let marker = if !indent.is_empty() && !text.starts_with(indent.as_str()) {
            if marker_indent.len() < indent.len() && text.starts_with(marker_indent.as_str()) {
                if let Some(m) = check_marker(src, &lines, i, content_idx, &marker_indent)? {
                    Some(m)
                } else {
                    return fail("bad indentation of a mapping entry");
                }
            } else {
                return fail("bad indentation of a mapping entry");
            }
        } else {
            check_marker(src, &lines, i, content_idx, &indent)?
        };
        match marker {
            Some(Marker::Empty) => return empty(),
            Some(Marker::Stop(at)) => {
                end = at;
                break;
            }
            None => {}
        }
    }
    Ok((lines[content_idx].start, end, indent))
}

/// the root value of the YAML body that starts at `from`
fn body(src: &str, from: usize, _anchors: bool) -> R<Value> {
    let (start, end, indent) = slice_body(src, from)?;
    let tree = reader::parse(&src[start..end], &indent)?;
    if let Some(root) = tree.root {
        complex_key(&tree, root)?;
    }
    let Some(root) = tree.root else { return fail("expected a YAML value, got the end of the text") };
    let mut b = Builder { tree: &tree, built: HashMap::new() };
    Ok(b.node(root, ROOT_PATH.to_string(), ROOT_PATH.to_string()))
}

/// `?` as a plain scalar or key that starts an explicit key, which the YAML diagram does not take
fn is_complex_question(tree: &Tree, start: usize, end: usize) -> bool {
    let raw = &tree.src[start..end.min(tree.src.len())];
    if raw.first() != Some(&'?') {
        return false;
    }
    if raw.len() == 1 {
        return tree.src.get(end) != Some(&':');
    }
    yaml::is_js_space(raw[1])
}

fn complex_key(tree: &Tree, n: usize) -> R<()> {
    let node = &tree.nodes[n];
    match &node.kind {
        Kind::Alias { .. } => Ok(()),
        Kind::Scalar { style, .. } => {
            if *style == Style::Plain && is_complex_question(tree, node.start, node.end) {
                return fail("complex (`?`) mapping keys are not supported");
            }
            Ok(())
        }
        Kind::Seq(items) => items.iter().try_for_each(|&i| complex_key(tree, i)),
        Kind::Map(pairs) => {
            for p in pairs {
                if is_complex_question(tree, p.key_start, p.key_end) {
                    return fail("complex (`?`) mapping keys are not supported");
                }
                complex_key(tree, p.value)?;
            }
            Ok(())
        }
    }
}

struct Builder<'t> {
    tree: &'t Tree,
    /// the AST id each built node got
    built: HashMap<usize, String>,
}

impl Builder<'_> {
    fn scalar(&self, n: usize, path: String, ast: String) -> Value {
        let node = &self.tree.nodes[n];
        let Kind::Scalar { value, style } = &node.kind else { unreachable!() };
        match value {
            Scalar::Null => Value::Null { path, ast },
            Scalar::Bool(value) => Value::Boolean { value: *value, path, ast },
            Scalar::Num(f) => {
                let raw: String = self.tree.src[node.start..node.end.min(self.tree.src.len())].iter().collect();
                let t = raw.trim_matches(yaml::is_js_space);
                let text = if t.is_empty() { reader::js_num(*f) } else { t.to_string() };
                Value::Number { text, path, ast }
            }
            Scalar::Str(value) => Value::String { value: value.clone(), multiline: *style == Style::Literal, path, ast },
        }
    }

    fn node(&mut self, n: usize, path: String, ast: String) -> Value {
        match &self.tree.nodes[n].kind {
            Kind::Alias { name, target } => self.alias(name, *target, path, ast),
            Kind::Scalar { .. } => {
                self.built.insert(n, ast.clone());
                self.scalar(n, path, ast)
            }
            Kind::Seq(items) => {
                self.built.insert(n, ast.clone());
                let mut out = Vec::with_capacity(items.len());
                for (i, &item) in items.iter().enumerate() {
                    out.push(self.node(item, index_path(&path, i), index_path(&ast, i)));
                }
                Value::Array { items: out, path, ast }
            }
            Kind::Map(pairs) => {
                self.built.insert(n, ast.clone());
                let mut members = Vec::with_capacity(pairs.len());
                let mut seen: HashMap<&str, usize> = HashMap::new();
                for p in pairs {
                    let c = seen.entry(p.key.as_str()).or_insert(0);
                    *c += 1;
                    let c = *c;
                    let id = key_path(&ast, &p.key);
                    let child_ast = if c == 1 { id } else { format!("{id}@{c}") };
                    let value = self.node(p.value, key_path(&path, &p.key), child_ast);
                    members.push(Member { key: p.key.clone(), value });
                }
                Value::Object { members, path, ast }
            }
        }
    }

    fn alias(&mut self, name: &str, target: usize, path: String, ast: String) -> Value {
        if matches!(self.tree.nodes[target].kind, Kind::Scalar { .. }) {
            let target_ast = self.built.get(&target).cloned().unwrap_or_else(|| ast.clone());
            let scalar = self.scalar(target, path.clone(), target_ast.clone());
            return Value::Alias { name: name.to_string(), target: target_ast, scalar: Some(Box::new(scalar)), path, ast };
        }
        match self.built.get(&target).cloned() {
            None => self.node(target, path, ast),
            Some(t) => Value::Alias { name: name.to_string(), target: t, scalar: None, path, ast },
        }
    }
}
