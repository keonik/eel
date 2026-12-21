//! The JSON diagram parser: recursive descent over the lexer's tokens, the grammar of Mermaid
//! 13's `diagram-json` (`grammar/json.ebnf`):
//!
//! ```text
//! json      = { NEWLINE } Header { NEWLINE { NEWLINE } line } { NEWLINE } EOF
//! line      = statement | value          (one value at most)
//! statement = Direction | ClassDef | Class | Style | Fold | AccTitle | AccDescr
//! ```
//!
//! The document is strict RFC 8259 JSON. It stops at the first problem, as Mermaid rejects the
//! same texts. Paths named by `class`, `style` and folds are resolved once the value is read.

use super::lex::{K, Tok, number_ok, read_string};
use super::model::*;
use crate::shared::yaml;

type R<T> = Result<T, String>;

/// how deep objects and arrays may nest
pub const MAX_DEPTH: usize = 256;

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

pub struct Parser<'a> {
    src: &'a str,
    toks: &'a [Tok],
    i: usize,
    st: Styles,
    direction: &'static str,
    acc_title: String,
    acc_descr: String,
}

fn fail<T>(m: &str) -> R<T> {
    Err(format!("Invalid JSON: {m}."))
}

/// `[A-Za-z_][\w-]*`
pub(crate) fn class_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && (b[0].is_ascii_alphabetic() || b[0] == b'_') && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
}

/// where the path that starts at `from` of a `class` list ends: at a comma outside a quoted key
pub(crate) fn list_end(token: &str, from: usize) -> usize {
    let b = token.as_bytes();
    let mut quoted = false;
    let mut j = from;
    while j < b.len() {
        match b[j] {
            b'\\' if quoted => j += 1,
            b'"' => quoted = !quoted,
            b',' if !quoted => return j,
            _ => {}
        }
        j += 1;
    }
    b.len()
}

struct Place<'p> {
    path: &'p str,
    ast: &'p str,
    depth: usize,
}

impl<'a> Parser<'a> {
    pub fn new(src: &'a str, toks: &'a [Tok]) -> Self {
        Parser { src, toks, i: 0, st: Styles::default(), direction: "LR", acc_title: String::new(), acc_descr: String::new() }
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
        fail(&format!("expected {what}, got {}", found(self.k(), self.text())))
    }

    pub fn parse(mut self, title: Option<String>) -> R<Document> {
        while self.eat(K::Newline) {}
        if self.k() != K::Header {
            return self.expected("`json` or `json-beta`");
        }
        self.i += 1;
        if self.k() != K::Newline && self.k() != K::Eof {
            return fail("the header stands alone on its line");
        }
        let root = self.document()?;
        Ok(self.model(root, title))
    }

    /// the lines after the header, each a statement or the value, then `EOF`
    fn document(&mut self) -> R<Value> {
        let mut read: Option<Value> = None;
        loop {
            while self.eat(K::Newline) {}
            if self.k() == K::Eof {
                return match read {
                    Some(v) => Ok(v),
                    None => self.expected("a JSON value"),
                };
            }
            let statement = self.statement()?;
            if !statement {
                if read.is_some() {
                    return fail("unexpected text after the JSON value");
                }
                read = Some(self.value(Place { path: ROOT_PATH, ast: ROOT_PATH, depth: 0 })?);
            }
            // the line break or the end of the text after a statement or the value
            if self.k() != K::Newline && self.k() != K::Eof {
                if !statement {
                    return fail("unexpected text after the JSON value");
                }
                return self.expected("the end of the line after the statement");
            }
        }
    }

    fn value(&mut self, p: Place) -> R<Value> {
        let (path, ast) = (p.path.to_string(), p.ast.to_string());
        match self.k() {
            K::LBrace => self.object(p),
            K::LBracket => self.array(p),
            K::String => {
                let value = self.string()?;
                Ok(Value::String { value, path, ast })
            }
            K::Number => {
                let text = self.text();
                if !number_ok(text) {
                    return fail("this is not a JSON number");
                }
                self.i += 1;
                Ok(Value::Number { text: text.to_string(), path, ast })
            }
            K::True | K::False => {
                let value = self.k() == K::True;
                self.i += 1;
                Ok(Value::Boolean { value, path, ast })
            }
            K::Null => {
                self.i += 1;
                Ok(Value::Null { path, ast })
            }
            _ => self.expected("a value: a string, a number, an object, an array, `true`, `false` or `null`"),
        }
    }

    fn string(&mut self) -> R<String> {
        match read_string(self.text()) {
            Ok(s) => {
                self.i += 1;
                Ok(s)
            }
            Err(()) => fail("this string is not valid JSON"),
        }
    }

    fn open(&mut self, p: &Place) -> R<()> {
        if p.depth >= MAX_DEPTH {
            return fail(&format!("the value is nested deeper than {MAX_DEPTH} levels"));
        }
        self.i += 1;
        Ok(())
    }

    fn object(&mut self, p: Place) -> R<Value> {
        self.open(&p)?;
        let mut members: Vec<Member> = Vec::new();
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        if self.k() != K::RBrace {
            loop {
                if self.k() != K::String {
                    return self.expected(if members.is_empty() { "a key in double quotes or `}`" } else { "a key in double quotes" });
                }
                let key = self.string()?;
                if !self.eat(K::Colon) {
                    return self.expected("`:` after the key");
                }
                let n = seen.entry(key.clone()).or_insert(0);
                *n += 1;
                let n = *n;
                let path = key_path(p.path, &key);
                // under a repeated key the ids go through its `@n`, so no two values share one
                let id = key_path(p.ast, &key);
                let ast = if n == 1 { id } else { format!("{id}@{n}") };
                let value = self.value(Place { path: &path, ast: &ast, depth: p.depth + 1 })?;
                members.push(Member { key, value });
                if !self.eat(K::Comma) {
                    break;
                }
            }
            if self.k() != K::RBrace {
                return self.expected("`,` or `}`");
            }
        }
        self.i += 1;
        Ok(Value::Object { members, path: p.path.to_string(), ast: p.ast.to_string() })
    }

    fn array(&mut self, p: Place) -> R<Value> {
        self.open(&p)?;
        let mut items: Vec<Value> = Vec::new();
        if self.k() != K::RBracket {
            loop {
                if self.k() == K::RBracket {
                    return self.expected("a value");
                }
                let path = index_path(p.path, items.len());
                let ast = index_path(p.ast, items.len());
                items.push(self.value(Place { path: &path, ast: &ast, depth: p.depth + 1 })?);
                if !self.eat(K::Comma) {
                    break;
                }
            }
            if self.k() != K::RBracket {
                return self.expected("`,` or `]`");
            }
        }
        self.i += 1;
        Ok(Value::Array { items, path: p.path.to_string(), ast: p.ast.to_string() })
    }

    /// the statement at the cursor, if one starts there; whether one did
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
        if !title && !image.ends_with('}') {
            let rest = image["accDescr".len()..].trim_start_matches([' ', '\t']);
            if rest.starts_with('{') {
                return fail("the `accDescr {` has no closing `}`");
            }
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
        let text = self.text();
        let Some(path) = read_path(text) else { return fail("this is not a path") };
        self.i += 1;
        let data = self.text();
        let Some(view) = fold_view(data) else {
            return fail("`@{ ... }` in a JSON diagram takes only `view: collapsed` or `view: expanded`, which fold or open a subtree");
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
                return fail(&format!("`{n}` is not a class name; a class name is letters, digits, `_` and `-`, starting with a letter or `_`"));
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
        let mut by_path: std::collections::HashMap<&str, &Value> = std::collections::HashMap::new();
        fn visit<'v>(v: &'v Value, out: &mut std::collections::HashMap<&'v str, &'v Value>) {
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
            let v = by_path.get(path.as_str());
            if *collapsed && path == ROOT_PATH {
                continue;
            }
            let Some(v) = v else { continue };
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

fn found(k: K, text: &str) -> String {
    match k {
        K::Error => format!("`{}`", text.chars().take(24).collect::<String>()),
        K::Newline => "a line break".into(),
        K::Eof => "the end of the text".into(),
        _ => "this text".into(),
    }
}

/// the view an `@{ view: ... }` names when it is closed and holds exactly one: true for `collapsed`
pub(crate) fn fold_view(data: &str) -> Option<bool> {
    if !data.starts_with("@{") || !data.ends_with('}') {
        return None;
    }
    let v = yaml::parse(&data[1..], "").ok()?;
    let m = v.as_object()?;
    if m.len() != 1 {
        return None;
    }
    match m.get("view")?.as_str()? {
        "collapsed" => Some(true),
        "expanded" => Some(false),
        _ => None,
    }
}

pub(crate) fn one_line(text: &str) -> String {
    super::super::info::one_line(text)
}

pub(crate) fn acc_descr_value(image: &str) -> String {
    super::super::info::acc_descr_value(image)
}
