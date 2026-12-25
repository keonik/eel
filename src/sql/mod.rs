mod lex;

use crate::parse::{Attr, Card, Entity, Model, Rel};
use lex::{Kind, Lexer, Tok, line_of};
use std::collections::{HashMap, HashSet};

const DEFAULT_SCHEMAS: [&str; 3] = ["public", "dbo", "main"];
const ENUM_COMMENT_CHARS: usize = 40;

#[derive(Clone, Debug)]
struct Name {
    schema: String,
    name: String,
}

impl Name {
    fn scope(&self) -> String {
        let s = self.schema.to_lowercase();
        if DEFAULT_SCHEMAS.contains(&s.as_str()) { String::new() } else { s }
    }

    fn key(&self) -> (String, String) {
        (self.scope(), self.name.to_lowercase())
    }

    fn qualified(&self) -> String {
        if self.scope().is_empty() { self.name.clone() } else { format!("{}.{}", self.schema, self.name) }
    }
}

#[derive(Debug)]
struct Column {
    name: String,
    ty: String,
    not_null: bool,
    comment: String,
    values: Vec<String>,
}

#[derive(Debug)]
struct ForeignKey {
    columns: Vec<String>,
    target: Name,
}

#[derive(Debug)]
struct Table {
    name: Name,
    columns: Vec<Column>,
    primary: Vec<String>,
    unique: Vec<Vec<String>>,
}

#[derive(Default)]
struct Schema {
    tables: Vec<Table>,
    index: HashMap<(String, String), usize>,
    foreign: Vec<(usize, ForeignKey)>,
    enums: HashMap<String, Vec<String>>,
    partition_parents: HashMap<(String, String), Name>,
}

struct Cursor<'t, 'a> {
    toks: &'t [Tok<'a>],
    i: usize,
}

impl<'t, 'a> Cursor<'t, 'a> {
    fn new(toks: &'t [Tok<'a>]) -> Self {
        Cursor { toks, i: 0 }
    }

    fn peek(&self) -> Option<Tok<'a>> {
        self.toks.get(self.i).copied()
    }

    fn peek_is(&self, ahead: usize, word: &str) -> bool {
        self.toks.get(self.i + ahead).is_some_and(|t| t.is(word))
    }

    fn done(&self) -> bool {
        self.i >= self.toks.len()
    }

    fn eat(&mut self, words: &[&str]) -> bool {
        let all = words.iter().enumerate().all(|(n, w)| self.peek_is(n, w));
        if all {
            self.i += words.len();
        }
        all
    }

    fn ident(&mut self) -> Option<String> {
        let t = self.peek().filter(|t| matches!(t.kind, Kind::Word | Kind::Quoted | Kind::Str))?;
        self.i += 1;
        Some(t.unquoted())
    }

    fn name(&mut self) -> Option<Name> {
        let mut parts = vec![self.ident()?];
        while self.eat(&["."]) {
            parts.push(self.ident()?);
        }
        let name = parts.pop()?;
        Some(Name { schema: parts.pop().unwrap_or_default(), name })
    }

    fn group(&mut self) -> Option<&'t [Tok<'a>]> {
        if !self.peek_is(0, "(") {
            return None;
        }
        let (start, mut depth) = (self.i + 1, 0);
        while let Some(t) = self.peek() {
            self.i += 1;
            if t.is("(") {
                depth += 1;
            } else if t.is(")") {
                depth -= 1;
                if depth == 0 {
                    return Some(&self.toks[start..self.i - 1]);
                }
            }
        }
        None
    }

    fn skip_one(&mut self) {
        if self.group().is_none() {
            self.i += 1;
        }
    }

    fn column_list(&mut self) -> Vec<String> {
        while !self.done() && !self.peek_is(0, "(") {
            self.i += 1;
        }
        let Some(inner) = self.group() else { return vec![] };
        split_commas(inner).filter_map(|part| Cursor::new(part).ident()).collect()
    }
}

fn split_commas<'t, 'a>(toks: &'t [Tok<'a>]) -> impl Iterator<Item = &'t [Tok<'a>]> {
    let mut depth = 0i32;
    toks.split(move |t| {
        if t.is("(") {
            depth += 1;
        } else if t.is(")") {
            depth -= 1;
        }
        depth == 0 && t.is(",")
    })
    .filter(|part| !part.is_empty())
}

fn plain_columns(toks: &[Tok]) -> Option<Vec<String>> {
    split_commas(toks)
        .map(|part| {
            let expression = part.get(1).is_some_and(|t| t.is("(")) && part.get(2).is_none_or(|t| t.kind != Kind::Num);
            Cursor::new(part).ident().filter(|_| !expression)
        })
        .collect()
}

fn ends_type(c: &Cursor) -> bool {
    const WORDS: [&str; 17] = ["not", "null", "default", "primary", "unique", "references", "check", "constraint", "collate", "generated", "as", "auto_increment", "autoincrement", "comment", "key", "on", "charset"];
    WORDS.iter().any(|w| c.peek_is(0, w)) || (c.peek_is(0, "character") && c.peek_is(1, "set"))
}

fn type_text(toks: &[Tok]) -> String {
    let mut out = String::new();
    let mut glue = true;
    for (i, t) in toks.iter().enumerate() {
        let default_schema = DEFAULT_SCHEMAS.iter().any(|s| t.unquoted().eq_ignore_ascii_case(s));
        if default_schema && toks.get(i + 1).is_some_and(|n| n.is(".")) || t.is(".") && out.is_empty() {
            continue;
        }
        let tight = ["(", ")", "[", "]", ",", "."].iter().any(|p| t.is(p));
        if !glue && !tight {
            out.push(' ');
        }
        if t.kind == Kind::Quoted {
            out.push_str(&t.unquoted());
        } else {
            out.push_str(t.text);
        }
        glue = ["(", "[", ".", ","].iter().any(|p| t.is(p));
    }
    out
}

fn strings(toks: &[Tok]) -> Vec<String> {
    toks.iter().filter(|t| t.kind == Kind::Str).map(Tok::unquoted).collect()
}

impl Schema {
    fn statement(&mut self, toks: &[Tok], src: &str) -> Result<(), String> {
        let mut c = Cursor::new(toks);
        if c.eat(&["create", "unique", "index"]) {
            self.unique_index(c);
        } else if c.eat(&["create"]) {
            c.eat(&["or", "replace"]);
            while ["global", "local", "temporary", "temp", "unlogged"].iter().any(|w| c.eat(&[w])) {}
            if c.eat(&["table"]) {
                self.create_table(c).map_err(|e| format!("line {}: {e}", line_of(src, toks[0].at)))?;
            } else if c.eat(&["type"])
                && let Some(name) = c.name().filter(|_| c.eat(&["as", "enum"]))
            {
                self.enums.insert(name.qualified().to_lowercase(), c.group().map(strings).unwrap_or_default());
            }
        } else if c.eat(&["alter", "table"]) {
            self.alter_table(c);
        } else if c.eat(&["comment", "on", "column"]) {
            self.column_comment(c);
        }
        Ok(())
    }

    fn unique_index(&mut self, mut c: Cursor) {
        while !c.done() && !c.eat(&["on"]) {
            c.i += 1;
        }
        c.eat(&["only"]);
        let Some(table) = c.name() else { return };
        while !c.done() && !c.peek_is(0, "(") {
            c.i += 1;
        }
        let Some(columns) = c.group().and_then(plain_columns) else { return };
        let partial = c.toks[c.i..].iter().any(|t| t.is("where"));
        if let Some(at) = self.find(&table, "").filter(|_| !partial) {
            self.tables[at].unique.push(columns);
        }
    }

    fn create_table(&mut self, mut c: Cursor) -> Result<(), String> {
        c.eat(&["if", "not", "exists"]);
        let name = c.name().ok_or("CREATE TABLE without a table name")?;
        if name.name.to_lowercase().starts_with("sqlite_") || self.index.contains_key(&name.key()) {
            return Ok(());
        }
        if c.eat(&["partition", "of"]) {
            if let Some(parent) = c.name() {
                self.partition_parents.insert(name.key(), parent);
            }
            return Ok(());
        }
        if !c.peek_is(0, "(") {
            return Ok(());
        }
        let body = c.group().ok_or_else(|| format!("CREATE TABLE {} has no closing `)`", name.name))?;
        let at = self.tables.len();
        self.index.insert(name.key(), at);
        self.tables.push(Table { name, columns: vec![], primary: vec![], unique: vec![] });
        for part in split_commas(body) {
            self.element(at, Cursor::new(part));
        }
        Ok(())
    }

    fn element(&mut self, at: usize, mut c: Cursor) {
        let named = c.eat(&["constraint"]);
        if named && !["primary", "unique", "foreign", "check"].iter().any(|w| c.peek_is(0, w)) {
            c.ident();
        }
        if !self.table_constraint(at, &mut c) && !named && !is_index(&c) {
            self.column(at, c);
        }
    }

    fn table_constraint(&mut self, at: usize, c: &mut Cursor) -> bool {
        if c.eat(&["primary", "key"]) {
            let columns = c.column_list();
            self.tables[at].primary = columns;
        } else if c.eat(&["unique"]) {
            let columns = c.column_list();
            self.tables[at].unique.push(columns);
        } else if c.eat(&["foreign", "key"]) {
            let columns = c.column_list();
            if c.eat(&["references"]) {
                self.references(at, columns, c);
            }
        } else {
            return false;
        }
        true
    }

    fn references(&mut self, at: usize, columns: Vec<String>, c: &mut Cursor) {
        let Some(target) = c.name() else { return };
        c.group();
        if !columns.is_empty() {
            self.foreign.push((at, ForeignKey { columns, target }));
        }
    }

    fn column(&mut self, at: usize, mut c: Cursor) {
        let Some(name) = c.ident() else { return };
        let start = c.i;
        while !c.done() && !ends_type(&c) {
            c.skip_one();
        }
        let ty = &c.toks[start..c.i];
        let listed = ty.first().is_some_and(|t| t.is("enum") || t.is("set"));
        let mut column = Column {
            name: name.clone(),
            ty: if listed { ty[0].text.to_lowercase() } else { type_text(ty) },
            not_null: false,
            comment: String::new(),
            values: if listed { strings(ty) } else { vec![] },
        };
        while !c.done() {
            if c.eat(&["not", "null"]) {
                column.not_null = true;
            } else if c.eat(&["unique", "key"]) || c.eat(&["unique"]) {
                self.tables[at].unique.push(vec![name.clone()]);
            } else if c.eat(&["primary", "key"]) || c.eat(&["key"]) {
                self.tables[at].primary.push(name.clone());
            } else if c.eat(&["references"]) {
                self.references(at, vec![name.clone()], &mut c);
            } else if c.eat(&["comment"]) {
                column.comment = c.ident().unwrap_or_default();
            } else if c.eat(&["default"]) || !c.eat(&["set", "null"]) {
                c.skip_one();
            }
        }
        if self.tables[at].column(&column.name).is_none() {
            self.tables[at].columns.push(column);
        }
    }

    fn alter_table(&mut self, mut c: Cursor) {
        c.eat(&["if", "exists"]);
        c.eat(&["only"]);
        let Some(name) = c.name() else { return };
        c.eat(&["*"]);
        if c.eat(&["attach", "partition"]) {
            if let Some(child) = c.name() {
                self.partition_parents.insert(child.key(), name);
            }
            return;
        }
        let Some(at) = self.find(&name, "") else { return };
        for part in split_commas(&c.toks[c.i..]) {
            let mut action = Cursor::new(part);
            if !action.eat(&["add"]) {
                continue;
            }
            if action.eat(&["column"]) {
                action.eat(&["if", "not", "exists"]);
                self.column(at, action);
            } else {
                self.element(at, action);
            }
        }
    }

    fn column_comment(&mut self, mut c: Cursor) {
        let mut parts = vec![];
        while let Some(p) = c.ident() {
            parts.push(p);
            if !c.eat(&["."]) {
                break;
            }
        }
        let text = if c.eat(&["is"]) { c.peek().filter(|t| t.kind == Kind::Str).map(|t| t.unquoted()) } else { None };
        let (Some(column), Some(table), Some(text)) = (parts.pop(), parts.pop(), text) else { return };
        let name = Name { schema: parts.pop().unwrap_or_default(), name: table };
        if let Some(at) = self.find(&name, "")
            && let Some(i) = self.tables[at].column(&column)
        {
            self.tables[at].columns[i].comment = text;
        }
    }

    fn find(&self, name: &Name, from_scope: &str) -> Option<usize> {
        let (scope, bare) = name.key();
        if !name.schema.is_empty() {
            return self.index.get(&(scope, bare)).copied();
        }
        let near = self.index.get(&(from_scope.to_string(), bare.clone())).or_else(|| self.index.get(&(String::new(), bare.clone()))).copied();
        near.or_else(|| {
            let mut same = self.tables.iter().enumerate().filter(|(_, t)| t.name.name.to_lowercase() == bare);
            same.next().map(|(i, _)| i).filter(|_| same.next().is_none())
        })
    }

    fn whole_table(&self, mut at: usize) -> usize {
        for _ in 0..self.partition_parents.len() {
            let table = &self.tables[at].name;
            match self.partition_parents.get(&table.key()).and_then(|parent| self.find(parent, &table.scope())) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at
    }

    fn model(self) -> Model {
        let mut model = Model::default();
        let shown: Vec<usize> = (0..self.tables.len()).filter(|&i| !self.partition_parents.contains_key(&self.tables[i].name.key())).collect();
        let mut bare = HashMap::<String, usize>::new();
        for &i in &shown {
            *bare.entry(self.tables[i].name.name.to_lowercase()).or_default() += 1;
        }
        let mut entity_of = HashMap::<usize, usize>::new();
        let mut foreign_columns = vec![HashSet::<String>::new(); self.tables.len()];
        for (at, key) in &self.foreign {
            foreign_columns[self.whole_table(*at)].extend(key.columns.iter().map(|c| c.to_lowercase()));
        }
        for &i in &shown {
            let t = &self.tables[i];
            entity_of.insert(i, model.entities.len());
            let name = if bare[&t.name.name.to_lowercase()] > 1 { t.name.qualified() } else { t.name.name.clone() };
            let attrs = t.columns.iter().map(|c| self.attr(t, c, foreign_columns[i].contains(&c.name.to_lowercase()))).collect();
            model.entities.push(Entity { name, attrs, style: Default::default() });
        }
        let mut missing = HashMap::<(String, String), usize>::new();
        let mut seen = HashSet::new();
        for (at, key) in &self.foreign {
            let at = self.whole_table(*at);
            let Some(&child) = entity_of.get(&at) else { continue };
            let t = &self.tables[at];
            let parent = match self.find(&key.target, &t.name.scope()) {
                Some(p) => match entity_of.get(&self.whole_table(p)) {
                    Some(&p) => p,
                    None => continue,
                },
                None => *missing.entry(key.target.key()).or_insert_with(|| {
                    model.entities.push(Entity { name: key.target.qualified(), attrs: vec![], style: Default::default() });
                    model.entities.len() - 1
                }),
            };
            let columns: HashSet<String> = key.columns.iter().map(|c| c.to_lowercase()).collect();
            if !seen.insert((child, parent, key.columns.join(",").to_lowercase())) {
                continue;
            }
            let required = key.columns.iter().all(|c| t.requires(c));
            let covers = |set: &[String]| !set.is_empty() && set.iter().all(|c| columns.contains(&c.to_lowercase()));
            let at_most_one = covers(&t.primary) || t.unique.iter().any(|u| covers(u));
            model.rels.push(Rel {
                a: parent,
                b: child,
                ca: if required { Card::One } else { Card::ZeroOne },
                cb: if at_most_one { Card::ZeroOne } else { Card::ZeroMany },
                dashed: false,
                label: key.columns.join(", "),
            });
        }
        if !missing.is_empty() {
            let names: Vec<_> = model.entities[model.entities.len() - missing.len()..].iter().map(|e| e.name.clone()).collect();
            model.notes.push(format!("referenced but not defined here, drawn empty: {}", names.join(", ")));
        }
        let hidden = self.tables.len() - shown.len();
        if hidden > 0 {
            model.notes.push(format!("{hidden} table partitions are not drawn (their parent table is)"));
        }
        model
    }

    fn attr(&self, t: &Table, c: &Column, foreign: bool) -> Attr {
        let same = |x: &String| x.eq_ignore_ascii_case(&c.name);
        let primary = t.primary.iter().any(same);
        let unique = !primary && t.unique.iter().any(|u| u.len() == 1 && same(&u[0]));
        let marks: Vec<&str> = [(primary, "PK"), (foreign, "FK"), (unique, "UK")].iter().filter_map(|&(on, m)| on.then_some(m)).collect();
        let enum_name = c.ty.trim_end_matches("[]").to_lowercase();
        let values = if c.values.is_empty() { self.enums.get(&enum_name) } else { Some(&c.values) };
        let comment = match values {
            Some(v) if c.comment.is_empty() => listing(v),
            _ => c.comment.split_whitespace().collect::<Vec<_>>().join(" "),
        };
        Attr { ty: c.ty.clone(), name: c.name.clone(), marks: marks.join(", "), comment }
    }
}

impl Table {
    fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name.eq_ignore_ascii_case(name))
    }

    fn requires(&self, name: &str) -> bool {
        self.primary.iter().any(|p| p.eq_ignore_ascii_case(name)) || self.column(name).is_some_and(|i| self.columns[i].not_null)
    }
}

fn listing(values: &[String]) -> String {
    let mut out = String::new();
    for v in values {
        if !out.is_empty() && out.chars().count() + v.chars().count() + 2 > ENUM_COMMENT_CHARS {
            out.push_str(", …");
            break;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(v);
    }
    out
}

fn is_index(c: &Cursor) -> bool {
    if c.peek_is(0, "check") || c.peek_is(0, "like") || c.peek_is(0, "exclude") && (c.peek_is(1, "using") || c.peek_is(1, "(")) {
        return true;
    }
    if !["key", "index", "fulltext", "spatial", "period"].iter().any(|w| c.peek_is(0, w)) {
        return false;
    }
    let mut rest = &c.toks[c.i + 1..];
    if rest.first().is_some_and(|t| t.is("key") || t.is("index")) {
        rest = &rest[1..];
    }
    let Some(open) = rest.iter().take(4).position(|t| t.is("(")) else { return false };
    if open > 1 && !rest[open - 2].is("using") {
        return false;
    }
    rest.get(open + 1).is_some_and(|t| matches!(t.kind, Kind::Word | Kind::Quoted | Kind::Punct))
}

pub fn parse(src: &str) -> Result<Model, String> {
    let mut lexer = Lexer::new(src);
    let mut schema = Schema::default();
    let mut toks = Vec::new();
    while lexer.statement(&mut toks)? {
        schema.statement(&toks, lexer.source())?;
    }
    if schema.tables.is_empty() {
        return Err("no CREATE TABLE statements with columns found".into());
    }
    Ok(schema.model())
}

#[cfg(test)]
mod tests;
