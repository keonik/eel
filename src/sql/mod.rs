mod cursor;
mod folder;
mod lex;
mod statements;

use crate::parse::{Attr, Card, Entity, Model, Rel};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

pub use folder::parse_dir;

const DEFAULT_SCHEMAS: [&str; 3] = ["public", "dbo", "main"];
const ENUM_COMMENT_CHARS: usize = 40;

#[derive(Clone, Debug, Default)]
pub(super) struct Name {
    pub(super) schema: String,
    pub(super) name: String,
}

impl Name {
    pub(super) fn scope(&self) -> String {
        let s = self.schema.to_lowercase();
        if DEFAULT_SCHEMAS.contains(&s.as_str()) { String::new() } else { s }
    }

    pub(super) fn key(&self) -> (String, String) {
        (self.scope(), self.name.to_lowercase())
    }

    pub(super) fn qualified(&self) -> String {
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
    seq: u32,
    name: String,
    columns: Vec<String>,
    target: Name,
}

#[derive(Debug)]
struct Unique {
    name: String,
    columns: Vec<String>,
}

#[derive(Debug, Default)]
struct Table {
    name: Name,
    columns: Vec<Column>,
    primary: Vec<String>,
    primary_name: Option<String>,
    unique: Vec<Unique>,
    foreign: Vec<ForeignKey>,
}

#[derive(Default)]
struct Schema {
    tables: Vec<Option<Table>>,
    index: HashMap<(String, String), usize>,
    next_key: u32,
    enums: HashMap<String, Vec<String>>,
    partition_parents: HashMap<(String, String), Name>,
}

impl Schema {
    fn table(&mut self, at: usize) -> Option<&mut Table> {
        self.tables.get_mut(at)?.as_mut()
    }

    fn live(&self) -> impl Iterator<Item = (usize, &Table)> {
        self.tables.iter().enumerate().filter_map(|(i, t)| Some((i, t.as_ref()?)))
    }

    fn finished(self) -> Result<Model, String> {
        if self.live().next().is_none() {
            return Err("no CREATE TABLE statements with columns found".into());
        }
        Ok(self.model())
    }

    pub(super) fn find(&self, name: &Name, from_scope: &str) -> Option<usize> {
        let (scope, bare) = name.key();
        if !name.schema.is_empty() {
            return self.index.get(&(scope, bare)).copied();
        }
        let near = self.index.get(&(from_scope.to_string(), bare.clone())).or_else(|| self.index.get(&(String::new(), bare.clone()))).copied();
        near.or_else(|| {
            let mut same = self.live().filter(|(_, t)| t.name.name.to_lowercase() == bare);
            same.next().map(|(i, _)| i).filter(|_| same.next().is_none())
        })
    }

    fn whole_table(&self, mut at: usize) -> usize {
        for _ in 0..self.partition_parents.len() {
            let Some(table) = self.tables[at].as_ref().map(|t| &t.name) else { break };
            match self.partition_parents.get(&table.key()).and_then(|parent| self.find(parent, &table.scope())) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at
    }

    fn model(&self) -> Model {
        let mut model = Model::default();
        let shown: Vec<(usize, &Table)> = self.live().filter(|(_, t)| !self.partition_parents.contains_key(&t.name.key())).collect();
        let mut bare = HashMap::<String, usize>::new();
        for (_, t) in &shown {
            *bare.entry(t.name.name.to_lowercase()).or_default() += 1;
        }
        let mut entity_of = HashMap::<usize, usize>::new();
        let mut keys: Vec<(usize, &ForeignKey)> = self.live().flat_map(|(at, t)| t.foreign.iter().map(move |key| (at, key))).map(|(at, key)| (self.whole_table(at), key)).collect();
        keys.sort_by_key(|(_, key)| key.seq);
        let mut foreign_columns = HashMap::<usize, HashSet<String>>::new();
        for (at, key) in &keys {
            foreign_columns.entry(*at).or_default().extend(key.columns.iter().map(|c| c.to_lowercase()));
        }
        for &(i, t) in &shown {
            entity_of.insert(i, model.entities.len());
            let name = if bare[&t.name.name.to_lowercase()] > 1 { t.name.qualified() } else { t.name.name.clone() };
            let foreign = |c: &Column| foreign_columns.get(&i).is_some_and(|keys| keys.contains(&c.name.to_lowercase()));
            let attrs = t.columns.iter().map(|c| self.attr(t, c, foreign(c))).collect();
            model.entities.push(Entity { name, attrs, style: Default::default() });
        }
        let mut missing = HashMap::<(String, String), usize>::new();
        let mut seen = HashSet::new();
        for &(at, key) in &keys {
            let Some(&child) = entity_of.get(&at) else { continue };
            let Some(t) = &self.tables[at] else { continue };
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
            let at_most_one = covers(&t.primary) || t.unique.iter().any(|u| covers(&u.columns));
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
        let hidden = self.live().count() - shown.len();
        if hidden > 0 {
            model.notes.push(format!("{hidden} table partitions are not drawn (their parent table is)"));
        }
        model
    }

    fn attr(&self, t: &Table, c: &Column, foreign: bool) -> Attr {
        let same = |x: &String| x.eq_ignore_ascii_case(&c.name);
        let primary = t.primary.iter().any(same);
        let unique = !primary && t.unique.iter().any(|u| u.columns.len() == 1 && same(&u.columns[0]));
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

    fn drop_column(&mut self, name: &str) {
        let holds = |columns: &[String]| columns.iter().any(|c| c.eq_ignore_ascii_case(name));
        self.columns.retain(|c| !c.name.eq_ignore_ascii_case(name));
        self.unique.retain(|u| !holds(&u.columns));
        self.foreign.retain(|f| !holds(&f.columns));
        if holds(&self.primary) {
            self.primary.clear();
        }
    }

    fn drop_constraint(&mut self, name: &str) {
        let is = |other: &str| other.eq_ignore_ascii_case(name);
        let primary_name = self.primary_name.clone().unwrap_or_else(|| format!("{}_pkey", self.name.name));
        let ibfk = name.rsplit_once("_ibfk_").and_then(|(_, n)| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(1));
        if let Some(i) = self.foreign.iter().position(|f| is(&f.name)) {
            self.foreign.remove(i);
        } else if let Some(i) = self.unique.iter().position(|u| is(&u.name)) {
            self.unique.remove(i);
        } else if is(&primary_name) {
            self.primary.clear();
        } else if let Some(i) = ibfk.filter(|i| *i < self.foreign.len()) {
            self.foreign.remove(i);
        } else if let Some(i) = self.unique.iter().position(|u| is(&u.columns[0])) {
            self.unique.remove(i);
        }
    }

    fn rename_constraint(&mut self, old: &str, new: &str) {
        let names = self.foreign.iter_mut().map(|f| &mut f.name).chain(self.unique.iter_mut().map(|u| &mut u.name)).chain(self.primary_name.iter_mut());
        for name in names.filter(|n| n.eq_ignore_ascii_case(old)) {
            *name = new.to_string();
        }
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

fn without_down_sections(src: &str) -> Cow<'_, str> {
    const DOWN: [&str; 3] = ["-- migrate:down", "-- +goose down", "-- +migrate down"];
    const UP: [&str; 3] = ["-- migrate:up", "-- +goose up", "-- +migrate up"];
    let marks = |line: &str, markers: &[&str]| markers.iter().any(|m| line.trim_start().get(..m.len()).is_some_and(|start| start.eq_ignore_ascii_case(m)));
    if !src.lines().any(|line| marks(line, &DOWN)) {
        return Cow::Borrowed(src);
    }
    let mut down = false;
    let kept = src.lines().map(|line| {
        down = marks(line, &DOWN) || down && !marks(line, &UP);
        if down { "" } else { line }
    });
    Cow::Owned(kept.collect::<Vec<_>>().join("\n"))
}

pub fn parse(src: &str) -> Result<Model, String> {
    let mut schema = Schema::default();
    schema.script(&without_down_sections(src), lex::looks_like_mysql(src))?;
    schema.finished()
}

#[cfg(test)]
mod tests;
