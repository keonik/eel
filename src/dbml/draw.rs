use super::{Document, Endpoint, Table};
use crate::parse::{Attr, Card, Entity, Model, Rel};
use std::collections::{HashMap, HashSet};

const ENUM_COMMENT_CHARS: usize = 60;

fn card(relation: &str) -> Card {
    match relation {
        "1" => Card::One,
        "0..1" => Card::ZeroOne,
        "0..*" => Card::ZeroMany,
        _ => Card::OneMany,
    }
}

fn is_many(relation: &str) -> bool {
    relation.ends_with('*')
}

fn qualified(schema: Option<&String>, name: &str) -> String {
    schema.map_or_else(|| name.to_string(), |s| format!("{s}.{name}"))
}

fn shortened(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit - 1).chain(['…']).collect()
}

fn child_end(a: &Endpoint, b: &Endpoint, is_key: impl Fn(&Endpoint) -> bool) -> Option<usize> {
    match (is_many(a.relation), is_many(b.relation)) {
        (true, false) => Some(0),
        (false, true) => Some(1),
        (true, true) => None,
        (false, false) => Some(usize::from(is_key(a) && !is_key(b))),
    }
}

fn values_of<'a>(enums: &'a HashMap<(Option<&String>, &str), String>, field: &'a super::Field) -> Option<&'a String> {
    enums.get(&(field.type_schema.as_ref(), field.ty.as_str()))
}

fn comment(table: &Table, column: usize, enums: &HashMap<(Option<&String>, &str), String>) -> String {
    let field = &table.fields[column];
    let values = values_of(enums, field);
    let note = field.note.as_deref().and_then(|n| n.lines().find(|l| !l.trim().is_empty())).map(str::trim);
    match (note, values) {
        (Some(n), _) => shortened(n, ENUM_COMMENT_CHARS),
        (None, Some(v)) => shortened(v, ENUM_COMMENT_CHARS),
        (None, None) => String::new(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn model(doc: &Document) -> Model {
    let index: HashMap<(Option<&String>, &str), usize> = doc.tables.iter().enumerate().map(|(i, t)| ((t.schema.as_ref(), t.name.as_str()), i)).collect();
    let enums: HashMap<(Option<&String>, &str), String> = doc.enums.iter().map(|e| ((e.schema.as_ref(), e.name.as_str()), e.values.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(" | "))).collect();
    let find = |e: &Endpoint| index.get(&(e.schema.as_ref(), e.table.as_str())).copied();
    let is_key = |e: &Endpoint| {
        find(e).is_some_and(|t| {
            let table = &doc.tables[t];
            e.fields.iter().all(|f| table.fields.iter().any(|x| &x.name == f && x.pk) || table.indexes.iter().any(|i| i.pk && i.columns.iter().any(|c| &c.value == f)))
        })
    };

    let mut foreign: HashSet<(usize, &str)> = HashSet::new();
    let mut model = Model::default();
    for r in &doc.refs {
        let [first, second] = r.endpoints.as_slice() else { continue };
        let (Some(first_table), Some(second_table)) = (find(first), find(second)) else { continue };
        let child = child_end(first, second, is_key);
        if let Some(c) = child {
            let (table, end) = if c == 0 { (first_table, first) } else { (second_table, second) };
            foreign.extend(end.fields.iter().map(|f| (table, f.as_str())));
        }
        let ((a, parent), (b, kid)) = if child == Some(0) { ((second_table, second), (first_table, first)) } else { ((first_table, first), (second_table, second)) };
        let label = r.name.clone().unwrap_or_else(|| kid.fields.join(", "));
        model.rels.push(Rel { a, b, ca: card(parent.relation), cb: card(kid.relation), dashed: false, label });
    }

    for (t, table) in doc.tables.iter().enumerate() {
        let attrs = table
            .fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let indexed = |pk: bool| table.indexes.iter().any(|x| (if pk { x.pk } else { x.unique && x.columns.len() == 1 }) && x.columns.iter().any(|c| c.value == f.name));
                let mut marks = Vec::new();
                if f.pk || indexed(true) {
                    marks.push("PK");
                }
                if foreign.contains(&(t, f.name.as_str())) {
                    marks.push("FK");
                }
                if f.unique || indexed(false) {
                    marks.push("UK");
                }
                Attr { ty: if f.type_schema.is_some() && values_of(&enums, f).is_some() { qualified(f.type_schema.as_ref(), &f.ty) } else { f.ty.clone() }, name: f.name.clone(), marks: marks.join(", "), comment: comment(table, i, &enums) }
            })
            .collect();
        model.entities.push(Entity { name: qualified(table.schema.as_ref(), &table.name), attrs, style: Default::default() });
    }

    if !doc.table_groups.is_empty() {
        model.notes.push(format!("{} drawn ungrouped", plural(doc.table_groups.len(), "table group is", "table groups are")));
    }
    if !doc.notes.is_empty() {
        model.notes.push(format!("{} not drawn", plural(doc.notes.len(), "sticky note is", "sticky notes are")));
    }
    let table_notes = doc.tables.iter().filter(|t| t.note.is_some() || t.header_color.is_some()).count();
    if table_notes > 0 {
        model.notes.push(format!("table notes and header colours are not drawn ({})", plural(table_notes, "table", "tables")));
    }
    model
}
