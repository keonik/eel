use super::parse::{Attr, Body, Element, Line, Node, Stmt};
use super::{Document, Endpoint, Enum, EnumValue, Field, Group, Index, Member, Project, Ref, StickyNote, Table, Value};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

fn fail<T>(line: usize, what: impl std::fmt::Display) -> Result<T> {
    Err(format!("{what} (line {line})"))
}

fn variable(n: &Node) -> Option<&str> {
    match n {
        Node::Ident(s) | Node::Quoted(s) => Some(s),
        _ => None,
    }
}

fn members(n: &Node) -> Vec<&Node> {
    match n {
        Node::Infix(op, l, r) if op == "." => {
            let mut out = members(l);
            out.push(r);
            out
        }
        other => vec![other],
    }
}

fn path(n: &Node) -> Option<Vec<String>> {
    members(n).into_iter().map(|m| variable(m).map(str::to_string)).collect()
}

fn endpoint_path(n: &Node) -> Option<(Vec<String>, Vec<String>)> {
    let mut parts = members(n);
    let last = parts.pop()?;
    let columns = match last {
        Node::Tuple(items) => items.iter().map(|i| variable(i).map(str::to_string)).collect::<Option<Vec<_>>>()?,
        other => vec![variable(other)?.to_string()],
    };
    let table = parts.into_iter().map(|m| variable(m).map(str::to_string)).collect::<Option<Vec<_>>>()?;
    Some((table, columns))
}

fn split_name(mut parts: Vec<String>) -> (Option<String>, String) {
    let name = parts.pop().unwrap_or_default();
    let schema = parts.join(".");
    ((!schema.is_empty() && schema != "public").then_some(schema), name)
}

fn quoted(n: Option<&Node>) -> Option<&str> {
    match n? {
        Node::Str(s) | Node::Quoted(s) => Some(s),
        _ => None,
    }
}

fn js_number(text: &str) -> String {
    match text.parse::<f64>() {
        Ok(v) if v.is_finite() => format!("{v}"),
        _ => text.to_string(),
    }
}

fn signed_number(n: &Node) -> Option<String> {
    match n {
        Node::Num(s) => Some(js_number(s)),
        Node::Prefix(op, inner) if op == "+" => signed_number(inner),
        Node::Prefix(op, inner) if op == "-" => signed_number(inner).map(|v| match v.strip_prefix('-') {
            Some(positive) => positive.to_string(),
            None if v == "0" => v,
            None => format!("-{v}"),
        }),
        _ => None,
    }
}

fn hex_color(n: Option<&Node>) -> Option<&str> {
    match n? {
        Node::Color(c) if matches!(c.len(), 4 | 7) && c[1..].chars().all(|c| c.is_ascii_hexdigit()) => Some(c),
        _ => None,
    }
}

fn keyword(n: &Node) -> Option<String> {
    match n {
        Node::Ident(s) => Some(s.to_ascii_lowercase()),
        _ => None,
    }
}

fn is_metadata_value(n: Option<&Node>) -> bool {
    let Some(n) = n else { return false };
    let number = match n {
        Node::Prefix(op, inner) => matches!(op.as_str(), "+" | "-") && matches!(inner.as_ref(), Node::Num(_)),
        other => matches!(other, Node::Num(_)),
    };
    matches!(keyword(n).as_deref(), Some("true" | "false" | "none")) || number || quoted(Some(n)).is_some() || hex_color(Some(n)).is_some()
}

fn normalize_note(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let start = lines.iter().position(|l| !l.trim_start().is_empty()).unwrap_or(lines.len().saturating_sub(1));
    let kept = &lines[start..];
    let indent = |l: &str| l.chars().count() - l.trim_start().chars().count();
    let common = kept.iter().filter(|l| !l.trim_start().is_empty()).map(|l| indent(l)).min();
    match common {
        None => kept.join("\n"),
        Some(n) => kept.iter().map(|l| l.chars().skip(n).collect::<String>()).collect::<Vec<_>>().join("\n"),
    }
}

struct Settings<'a>(Vec<(String, Vec<&'a Attr>)>);

impl<'a> Settings<'a> {
    fn new(list: Option<&'a [Attr]>) -> Result<Self> {
        let mut out: Vec<(String, Vec<&Attr>)> = Vec::new();
        let mut index = HashMap::new();
        for attr in list.unwrap_or_default() {
            let Node::Words(words) = &attr.name else { return fail(attr.line, "a setting name must be a word") };
            let name = words.join(" ").to_ascii_lowercase();
            let at = *index.entry(name.clone()).or_insert_with(|| {
                out.push((name, Vec::new()));
                out.len() - 1
            });
            out[at].1.push(attr);
        }
        Ok(Self(out))
    }

    fn get(&self, name: &str) -> Option<&'a Attr> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, a)| a[0])
    }

    fn all(&self, name: &str) -> &[&'a Attr] {
        self.0.iter().find(|(n, _)| n == name).map_or(&[], |(_, a)| a)
    }

    fn each(&self, mut check: impl FnMut(&str, &'a Attr, usize) -> Result<()>) -> Result<()> {
        for (name, attrs) in &self.0 {
            for attr in attrs {
                check(name, attr, attrs.len())?;
            }
        }
        Ok(())
    }
}

fn once(name: &str, attr: &Attr, count: usize) -> Result<()> {
    if count > 1 { fail(attr.line, format!("`{name}` can only appear once")) } else { Ok(()) }
}

fn custom_setting(name: &str, attr: &Attr, count: usize) -> Result<()> {
    once(name, attr, count)?;
    if is_metadata_value(attr.value.as_ref()) { Ok(()) } else { fail(attr.line, format!("setting `{name}` needs a string, number, boolean or colour")) }
}

fn without_value(name: &str, attr: &Attr) -> Result<()> {
    if attr.value.is_some() { fail(attr.line, format!("`{name}` must not have a value")) } else { Ok(()) }
}

fn words_or_variable(n: Option<&Node>) -> Option<String> {
    match n? {
        Node::Words(w) => Some(w.join(" ")),
        other => variable(other).map(str::to_string),
    }
}

fn multiplicity(op: &str) -> Option<(&'static str, &'static str)> {
    Some(match op {
        "-" => ("1", "1"),
        "<>" => ("*", "*"),
        ">" => ("*", "1"),
        "<" => ("1", "*"),
        "-?" => ("1", "0..1"),
        "?-" => ("0..1", "1"),
        "?-?" => ("0..1", "0..1"),
        "?>" => ("0..*", "1"),
        ">?" => ("*", "0..1"),
        "?>?" => ("0..*", "0..1"),
        "?<" => ("0..1", "*"),
        "<?" => ("1", "0..*"),
        "?<?" => ("0..1", "0..*"),
        "?<>" => ("0..*", "*"),
        "<>?" => ("*", "0..*"),
        "?<>?" => ("0..*", "0..*"),
        _ => return None,
    })
}

#[derive(Clone)]
struct InlineRef {
    op: String,
    target: Node,
    line: usize,
}

#[derive(Default, Clone)]
struct Column {
    field: Field,
    refs: Vec<InlineRef>,
    deps: Vec<(Node, usize)>,
    default_path: Option<Vec<String>>,
    line: usize,
}

struct IndexLine {
    index: Index,
    line: usize,
}

#[derive(Default)]
struct Draft {
    table: Table,
    columns: Vec<std::rc::Rc<Column>>,
    injections: Vec<(usize, String, usize)>,
    indexes: Vec<IndexLine>,
    deps: Vec<(Node, usize)>,
    line: usize,
}

#[derive(Default)]
struct Collected<'a> {
    tables: Vec<Draft>,
    partials: Vec<Draft>,
    enums: Vec<(Enum, usize)>,
    enum_aliases: HashMap<String, (Option<String>, String)>,
    refs: Vec<&'a Element>,
    deps: Vec<&'a Element>,
    metadata: Vec<&'a Element>,
    views: Vec<&'a Element>,
    groups: Vec<&'a Element>,
    records: Vec<(&'a Element, Option<usize>)>,
    notes: Vec<StickyNote>,
    project: Option<Project>,
    ref_order: Vec<RefSource<'a>>,
}

#[derive(Clone, Copy)]
enum RefSource<'a> {
    Standalone(&'a Element),
    Table(usize),
}

fn lines(element: &Element) -> (Vec<&Line>, Vec<&Element>) {
    match &element.body {
        Body::Line(l) => (vec![l], vec![]),
        Body::Block(body) => {
            let mut fields = Vec::new();
            let mut children = Vec::new();
            for stmt in body {
                match stmt {
                    Stmt::Line(l) => fields.push(l),
                    Stmt::Element(e) => children.push(e.as_ref()),
                }
            }
            (fields, children)
        }
    }
}

fn block(element: &Element) -> Result<(Vec<&Line>, Vec<&Element>)> {
    if matches!(element.body, Body::Line(_)) {
        return fail(element.line, format!("`{}` needs a `{{ }}` body", element.kind));
    }
    Ok(lines(element))
}

fn no_name(element: &Element) -> Result<()> {
    if element.name.is_some() || element.alias.is_some() { fail(element.line, format!("`{}` takes no name", element.kind)) } else { Ok(()) }
}

fn no_settings(element: &Element) -> Result<()> {
    if element.settings.is_some() { fail(element.line, format!("`{}` takes no settings", element.kind)) } else { Ok(()) }
}

fn no_alias(element: &Element) -> Result<()> {
    if element.alias.is_some() { fail(element.line, format!("`{}` takes no alias", element.kind)) } else { Ok(()) }
}

fn no_children(element: &Element, children: &[&Element]) -> Result<()> {
    match children.first() {
        Some(c) => fail(c.line, format!("`{}` cannot be inside `{}`", c.kind, element.kind)),
        None => Ok(()),
    }
}

fn simple_name(element: &Element) -> Result<Option<String>> {
    match &element.name {
        None => Ok(None),
        Some(n) => match variable(n) {
            Some(s) => Ok(Some(s.to_string())),
            None => fail(element.line, format!("a `{}` name must be a single identifier", element.kind)),
        },
    }
}

fn dotted_name(element: &Element) -> Result<(Option<String>, String)> {
    let Some(name) = &element.name else { return fail(element.line, format!("`{}` needs a name", element.kind)) };
    match path(name) {
        Some(parts) => Ok(split_name(parts)),
        None => fail(element.line, format!("invalid `{}` name", element.kind)),
    }
}

fn alias_name(element: &Element) -> Result<Option<String>> {
    match &element.alias {
        None => Ok(None),
        Some(a) => match variable(a) {
            Some(s) => Ok(Some(s.to_string())),
            None => fail(element.line, "an alias must be a single identifier"),
        },
    }
}

fn note_text(note: &Element) -> Result<String> {
    let (fields, children) = lines(note);
    no_children(note, &children)?;
    let [field] = fields[..] else { return fail(note.line, "a note holds exactly one string") };
    match quoted(Some(&field.callee)) {
        Some(text) if field.args.is_empty() => Ok(normalize_note(text)),
        _ => fail(field.line, "a note holds exactly one quoted string"),
    }
}

fn inner_note(note: &Element) -> Result<String> {
    no_name(note)?;
    no_settings(note)?;
    note_text(note)
}

fn single_note(children: &[&Element]) -> Result<Option<String>> {
    let notes: Vec<_> = children.iter().filter(|c| c.kind == "note").collect();
    match notes[..] {
        [] => Ok(None),
        [note] => inner_note(note).map(Some),
        [_, second, ..] => fail(second.line, "duplicate note"),
    }
}

fn type_arguments(tuple: &Node) -> Option<String> {
    let Node::Tuple(items) = tuple else { return None };
    let words: Option<Vec<String>> = items.iter().map(|i| signed_number(i).map(|_| number_text(i)).or_else(|| quoted(Some(i)).map(str::to_string)).or_else(|| variable(i).map(str::to_string))).collect();
    Some(words?.join(","))
}

fn number_text(n: &Node) -> String {
    match n {
        Node::Num(s) => s.clone(),
        Node::Prefix(op, inner) => format!("{op}{}", number_text(inner)),
        _ => String::new(),
    }
}

fn column_type(n: &Node, line: usize) -> Result<(Option<String>, String)> {
    let invalid = || format!("invalid column type (line {line})");
    if !matches!(n, Node::Call(..) | Node::Index(..) | Node::Ident(_) | Node::Quoted(_) | Node::Str(_) | Node::Num(_) | Node::Color(_)) && !matches!(n, Node::Infix(op, ..) if op == ".") {
        return Err(invalid());
    }
    let mut suffix = String::new();
    let mut at = n;
    loop {
        match at {
            Node::Call(callee, tuple) => {
                suffix = format!("({}){suffix}", type_arguments(tuple).ok_or_else(invalid)?);
                at = callee;
            }
            Node::Index(array, items) => {
                let sizes: Option<Vec<String>> = items
                    .iter()
                    .map(|a| match (&a.name, &a.value) {
                        (name @ Node::Num(s), None) if signed_number(name).is_some() => Some(s.clone()),
                        _ => None,
                    })
                    .collect();
                suffix = format!("[{}]{suffix}", sizes.ok_or_else(invalid)?.join(","));
                at = array;
            }
            _ => break,
        }
    }
    let mut parts = path(at).ok_or_else(invalid)?;
    let name = parts.pop().ok_or_else(invalid)?;
    if parts.len() > 1 {
        return fail(line, "nested schemas are not supported");
    }
    let schema = parts.pop();
    Ok((schema, format!("{name}{suffix}")))
}

fn default_value(n: &Node) -> Option<(Value, Option<Vec<String>>)> {
    let value = |kind, value: String| Some((Value { kind, value }, None));
    if let Some(s) = quoted(Some(n)) {
        return value("string", s.to_string());
    }
    if let Some(v) = signed_number(n) {
        return value("number", v);
    }
    match n {
        Node::Ident(s) => {
            let word = s.to_ascii_lowercase();
            matches!(word.as_str(), "true" | "false" | "null").then(|| (Value { kind: "boolean", value: word }, None))
        }
        Node::Func(f) => value("expression", f.clone()),
        Node::Infix(op, ..) if op == "." => {
            let parts = path(n).filter(|p| matches!(p.len(), 2 | 3))?;
            Some((Value { kind: "string", value: parts[parts.len() - 1].clone() }, Some(parts)))
        }
        _ => None,
    }
}

fn column(line: &Line) -> Result<Column> {
    let at = line.line;
    let Some(name) = variable(&line.callee) else { return fail(at, "a column name must be an identifier") };
    let Some((type_node, rest)) = line.args.split_first() else { return fail(at, "a column must have a type") };
    let (type_schema, ty) = column_type(type_node, at)?;
    let mut column = Column { field: Field { name: name.to_string(), type_schema, ty, ..Field::default() }, line: at, ..Column::default() };
    let (list, inline) = match rest.split_last() {
        Some((Node::List(l), before)) => (Some(l.as_slice()), before),
        _ => (None, rest),
    };
    let settings = Settings::new(list)?;
    let mut inline_words = Vec::new();
    for part in inline {
        match keyword(part).as_deref() {
            Some(word @ ("pk" | "unique")) => inline_words.push(word.to_string()),
            _ => return fail(at, "inline column settings can only be `pk` or `unique`"),
        }
    }
    let count = |name: &str| settings.all(name).len() + inline_words.iter().filter(|w| *w == name).count();
    if count("pk") > 0 && count("primary key") > 0 {
        return fail(at, "use either `pk` or `primary key`");
    }
    if count("not null") > 0 && count("null") > 0 {
        return fail(at, "`null` and `not null` conflict");
    }
    for name in ["pk", "unique"] {
        if count(name) > 1 {
            return fail(at, format!("`{name}` can only appear once"));
        }
    }
    column.field.pk = count("pk") + count("primary key") > 0;
    column.field.unique = count("unique") > 0;
    column.field.not_null = count("not null") > 0;
    column.field.increment = count("increment") > 0;
    settings.each(|name, attr, n| {
        let value = attr.value.as_ref();
        match name {
            "pk" | "unique" => without_value(name, attr),
            "primary key" | "not null" | "null" | "increment" => once(name, attr, n).and_then(|()| without_value(name, attr)),
            "note" => once(name, attr, n).and_then(|()| match quoted(value) {
                Some(s) => {
                    column.field.note = Some(normalize_note(s));
                    Ok(())
                }
                None => fail(attr.line, "`note` must be a string"),
            }),
            "default" => once(name, attr, n).and_then(|()| match value.and_then(default_value) {
                Some((v, path)) => {
                    column.field.default = Some(v);
                    column.default_path = path;
                    Ok(())
                }
                None => fail(attr.line, "invalid `default` value"),
            }),
            "check" => match value {
                Some(Node::Func(_)) => Ok(()),
                _ => fail(attr.line, "`check` must be a `backtick` expression"),
            },
            "ref" => match value {
                Some(Node::Prefix(op, target)) if multiplicity(op).is_some() && path(target).is_some() => {
                    column.refs.push(InlineRef { op: op.clone(), target: target.as_ref().clone(), line: attr.line });
                    Ok(())
                }
                _ => fail(attr.line, "invalid inline `ref`"),
            },
            "dep" => match value {
                Some(Node::Prefix(op, target)) if matches!(op.as_str(), "->" | "<-") && path(target).is_some() => {
                    column.deps.push((target.as_ref().clone(), attr.line));
                    Ok(())
                }
                _ => fail(attr.line, "invalid inline `dep`"),
            },
            _ => custom_setting(name, attr, n),
        }
    })?;
    Ok(column)
}

struct SortedColumn<'a> {
    node: &'a Node,
    descending: bool,
}

fn index_part(node: &Node) -> Option<Vec<SortedColumn<'_>>> {
    let items: Vec<&Node> = match node {
        Node::Tuple(items) => items.iter().collect(),
        other => vec![other],
    };
    items
        .into_iter()
        .map(|item| {
            let (node, descending) = match item {
                Node::Index(array, order) => {
                    let [Attr { name: Node::Words(w), value: None, .. }] = order.as_slice() else { return None };
                    match w.join(" ").to_ascii_lowercase().as_str() {
                        "asc" => (array.as_ref(), false),
                        "desc" => (array.as_ref(), true),
                        _ => return None,
                    }
                }
                other => (other, false),
            };
            matches!(node, Node::Ident(_) | Node::Quoted(_) | Node::Func(_)).then_some(SortedColumn { node, descending })
        })
        .collect()
}

fn index_line(line: &Line) -> Result<IndexLine> {
    let at = line.line;
    let mut args: Vec<&Node> = std::iter::once(&line.callee).chain(&line.args).collect();
    let list = match args.last() {
        Some(Node::List(l)) => {
            args.pop();
            Some(l.as_slice())
        }
        _ => None,
    };
    let settings = Settings::new(list)?;
    let mut index = Index { pk: settings.get("pk").is_some(), unique: settings.get("unique").is_some(), ..Index::default() };
    settings.each(|name, attr, n| {
        once(name, attr, n)?;
        let value = attr.value.as_ref();
        match name {
            "pk" | "unique" => without_value(name, attr),
            "name" | "note" => {
                let Some(s) = quoted(value) else { return fail(attr.line, format!("`{name}` must be a string")) };
                if name == "name" {
                    index.name = Some(s.to_string());
                } else {
                    index.note = Some(s.to_string());
                }
                Ok(())
            }
            "type" => {
                let Some(s) = value.and_then(variable) else { return fail(attr.line, "`type` must be a word") };
                index.kind = Some(s.to_string());
                Ok(())
            }
            _ => fail(attr.line, format!("unknown index setting `{name}`")),
        }
    })?;
    for arg in args {
        let mut pieces = Vec::new();
        let mut at_node = arg;
        while let Node::Call(callee, tuple) = at_node {
            pieces.push(tuple.as_ref());
            at_node = callee;
        }
        pieces.push(at_node);
        for piece in pieces {
            let Some(columns) = index_part(piece) else { return fail(at, "invalid index field") };
            for c in columns {
                if c.descending && index.pk {
                    return fail(at, "a primary key column cannot be descending");
                }
                index.columns.push(match c.node {
                    Node::Func(f) => Value { kind: "expression", value: f.clone() },
                    other => Value { kind: "column", value: variable(other).unwrap_or_default().to_string() },
                });
            }
        }
    }
    Ok(IndexLine { index, line: at })
}

fn checks(element: &Element) -> Result<()> {
    no_name(element)?;
    no_settings(element)?;
    let (fields, children) = block(element)?;
    no_children(element, &children)?;
    for line in fields {
        let mut args: Vec<&Node> = std::iter::once(&line.callee).chain(&line.args).collect();
        if let Some(Node::List(l)) = args.last() {
            Settings::new(Some(l))?.each(|name, attr, n| {
                once(name, attr, n)?;
                if name == "name" && quoted(attr.value.as_ref()).is_some() { Ok(()) } else { fail(attr.line, "a check only takes `name: '…'`") }
            })?;
            args.pop();
        }
        if !matches!(args[..], [Node::Func(_)]) {
            return fail(line.line, "a check must be a `backtick` expression");
        }
    }
    Ok(())
}

fn table_like(element: &Element, partial: bool) -> Result<Draft> {
    let mut draft = Draft { line: element.line, ..Draft::default() };
    if partial {
        no_alias(element)?;
        let Some(name) = simple_name(element)? else { return fail(element.line, "a TablePartial needs a name") };
        draft.table.name = name;
    } else {
        (draft.table.schema, draft.table.name) = dotted_name(element)?;
        draft.table.alias = alias_name(element)?;
    }
    let settings = Settings::new(element.settings.as_deref())?;
    settings.each(|name, attr, n| {
        let value = attr.value.as_ref();
        match name {
            "headercolor" => once(name, attr, n).and_then(|()| match hex_color(value) {
                Some(c) => {
                    draft.table.header_color = Some(c.to_string());
                    Ok(())
                }
                None => fail(attr.line, "`headercolor` must be a colour"),
            }),
            "note" => once(name, attr, n).and_then(|()| match quoted(value) {
                Some(s) => {
                    draft.table.note = Some(normalize_note(s));
                    Ok(())
                }
                None => fail(attr.line, "`note` must be a string"),
            }),
            _ if partial => fail(attr.line, format!("unknown TablePartial setting `{name}`")),
            "dep" => match value {
                Some(Node::Prefix(op, target)) if matches!(op.as_str(), "->" | "<-") && path(target).is_some() => {
                    draft.deps.push((target.as_ref().clone(), attr.line));
                    Ok(())
                }
                _ => fail(attr.line, "invalid `dep`"),
            },
            _ => custom_setting(name, attr, n),
        }
    })?;
    let (fields, children) = block(element)?;
    for line in fields {
        match &line.callee {
            Node::Prefix(op, name) if op == "~" && !partial => {
                let Some(name) = variable(name).filter(|_| line.args.is_empty()) else { return fail(line.line, "a partial injection is `~name`") };
                draft.injections.push((draft.columns.len(), name.to_string(), line.line));
            }
            _ => draft.columns.push(std::rc::Rc::new(column(line)?)),
        }
    }
    if let Some(note) = single_note(&children)? {
        draft.table.note = Some(note);
    }
    for child in children {
        match child.kind.as_str() {
            "note" => {}
            "indexes" => {
                no_name(child)?;
                no_settings(child)?;
                let (lines, nested) = block(child)?;
                no_children(child, &nested)?;
                for line in lines {
                    draft.indexes.push(index_line(line)?);
                }
            }
            "checks" => checks(child)?,
            "records" if !partial => {}
            other => return fail(child.line, format!("`{other}` cannot be inside a table")),
        }
    }
    Ok(draft)
}

fn enumeration(element: &Element) -> Result<(Enum, Option<String>)> {
    let (schema, name) = dotted_name(element)?;
    let alias = alias_name(element)?;
    no_settings(element)?;
    let (fields, children) = lines(element);
    no_children(element, &children)?;
    if fields.is_empty() {
        return fail(element.line, "an enum needs at least one value");
    }
    let mut values: Vec<EnumValue> = Vec::new();
    let mut seen = HashSet::new();
    for line in fields {
        let Some(value) = variable(&line.callee) else { return fail(line.line, "an enum value must be an identifier") };
        let list = match line.args.as_slice() {
            [] => None,
            [Node::List(l)] => Some(l.as_slice()),
            _ => return fail(line.line, "an enum value takes only a setting list"),
        };
        let mut note = None;
        Settings::new(list)?.each(|name, attr, n| {
            once(name, attr, n)?;
            match quoted(attr.value.as_ref()).filter(|_| name == "note") {
                Some(s) => {
                    note = Some(normalize_note(s));
                    Ok(())
                }
                None => fail(attr.line, "an enum value only takes `note: '…'`"),
            }
        })?;
        if !seen.insert(value.to_string()) {
            return fail(line.line, format!("duplicate enum value `{value}`"));
        }
        values.push(EnumValue { name: value.to_string(), note });
    }
    Ok((Enum { schema, name, values }, alias))
}

fn custom_element(element: &Element, value_must_be_string: bool) -> Result<()> {
    no_name(element)?;
    no_settings(element)?;
    let Body::Line(line) = &element.body else { return fail(element.line, "a custom element takes `name: value`") };
    if !line.args.is_empty() || (value_must_be_string && quoted(Some(&line.callee)).is_none()) {
        return fail(element.line, "a custom element value must be one string");
    }
    Ok(())
}

fn project(element: &Element) -> Result<Project> {
    let mut project = Project { name: simple_name(element)?, ..Project::default() };
    no_alias(element)?;
    no_settings(element)?;
    let (fields, children) = block(element)?;
    if let Some(line) = fields.first() {
        return fail(line.line, "a Project has no inline fields");
    }
    project.note = single_note(&children)?;
    for child in children {
        if child.kind == "note" {
            continue;
        }
        if matches!(child.kind.as_str(), "table" | "enum" | "ref" | "tablegroup" | "tablepartial" | "project" | "indexes" | "checks" | "records" | "dep") {
            return fail(child.line, format!("`{}` cannot be inside a Project", child.kind));
        }
        custom_element(child, true)?;
        if child.kind == "database_type" {
            if let Body::Line(line) = &child.body {
                project.database_type = quoted(Some(&line.callee)).map(str::to_string);
            }
        }
    }
    Ok(project)
}

fn sticky_note(element: &Element) -> Result<StickyNote> {
    let (_, name) = dotted_name(element)?;
    no_alias(element)?;
    Settings::new(element.settings.as_deref())?.each(|name, attr, n| match name {
        "color" => once(name, attr, n).and_then(|()| if hex_color(attr.value.as_ref()).is_some() || attr.value.as_ref().and_then(keyword).as_deref() == Some("none") { Ok(()) } else { fail(attr.line, "`color` must be a colour") }),
        _ => custom_setting(name, attr, n),
    })?;
    Ok(StickyNote { name, content: note_text(element)? })
}

fn collect(program: &[Element]) -> Result<Collected<'_>> {
    let mut c = Collected::default();
    let mut note_names = HashSet::new();
    for element in program {
        match element.kind.as_str() {
            "table" => {
                let draft = table_like(element, false)?;
                c.ref_order.push(RefSource::Table(c.tables.len()));
                for child in lines(element).1.into_iter().filter(|e| e.kind == "records") {
                    c.records.push((child, Some(c.tables.len())));
                }
                c.tables.push(draft);
            }
            "tablepartial" => {
                let draft = table_like(element, true)?;
                c.partials.push(draft);
            }
            "enum" => {
                let (e, alias) = enumeration(element)?;
                if let Some(a) = alias {
                    if c.enum_aliases.insert(a.clone(), (e.schema.clone(), e.name.clone())).is_some() {
                        return fail(element.line, format!("enum `{a}` already exists"));
                    }
                }
                c.enums.push((e, element.line));
            }
            "ref" => {
                simple_name(element)?;
                no_alias(element)?;
                no_settings(element)?;
                c.ref_order.push(RefSource::Standalone(element));
                c.refs.push(element);
            }
            "dep" => {
                simple_name(element)?;
                no_alias(element)?;
                c.deps.push(element);
            }
            "tablegroup" => c.groups.push(element),
            "note" => {
                let note = sticky_note(element)?;
                if !note_names.insert(note.name.clone()) {
                    return fail(element.line, format!("duplicate note `{}`", note.name));
                }
                c.notes.push(note);
            }
            "project" => {
                if c.project.is_some() {
                    return fail(element.line, "only one Project is allowed");
                }
                c.project = Some(project(element)?);
            }
            "records" => c.records.push((element, None)),
            "diagramview" => {
                if element.name.is_none() {
                    return fail(element.line, "a DiagramView needs a name");
                }
                let (fields, _) = block(element)?;
                if let Some(line) = fields.iter().find(|l| !matches!(l.callee, Node::Wildcard)) {
                    return fail(line.line, "a DiagramView takes only `Tables`, `Notes`, `TableGroups` and `Schemas` blocks");
                }
                c.views.push(element);
            }
            "metadata" => c.metadata.push(element),
            "indexes" | "checks" => return fail(element.line, format!("`{}` must be inside a table", element.kind)),
            other => return fail(element.line, format!("unknown element `{other}`")),
        }
    }
    Ok(c)
}

struct Names {
    tables: HashMap<(Option<String>, String), usize>,
    schemas: HashSet<String>,
    columns: Vec<HashMap<String, usize>>,
}

impl Names {
    fn table(&self, parts: &[String], line: usize) -> Result<usize> {
        let (schema, name) = split_name(parts.to_vec());
        match self.tables.get(&(schema.clone(), name.clone())) {
            Some(&i) => Ok(i),
            None => match schema.filter(|s| !self.schemas.contains(s)) {
                Some(s) => fail(line, format!("schema `{s}` does not exist")),
                None => fail(line, format!("table `{name}` does not exist")),
            },
        }
    }

    fn column(&self, table: usize, name: &str, line: usize) -> Result<usize> {
        self.columns[table].get(name).copied().map_or_else(|| fail(line, format!("column `{name}` does not exist")), Ok)
    }

    fn endpoint(&self, node: &Node, own: Option<usize>, line: usize) -> Result<(usize, Vec<usize>)> {
        let Some((table_path, column_names)) = endpoint_path(node) else { return fail(line, "invalid column reference") };
        let table = match (table_path.is_empty(), own) {
            (true, Some(t)) => t,
            (true, None) => return fail(line, "invalid column reference"),
            (false, _) => self.table(&table_path, line)?,
        };
        let columns = column_names.iter().map(|c| self.column(table, c, line)).collect::<Result<_>>()?;
        Ok((table, columns))
    }
}

fn merge_partials(c: &mut Collected) -> Result<Vec<Vec<std::rc::Rc<Column>>>> {
    let by_name: HashMap<&str, usize> = c.partials.iter().enumerate().map(|(i, p)| (p.table.name.as_str(), i)).collect();
    let mut injected_all = Vec::new();
    for t in &mut c.tables {
        let mut chosen = Vec::new();
        let mut seen = HashSet::new();
        for (at, name, line) in &t.injections {
            let Some(&p) = by_name.get(name.as_str()) else { return fail(*line, format!("TablePartial `{name}` does not exist")) };
            if !seen.insert(name.as_str()) {
                return fail(*line, format!("duplicate partial `{name}`"));
            }
            chosen.push((*at, p));
        }
        let mut taken: HashSet<String> = t.columns.iter().map(|c| c.field.name.clone()).collect();
        let mut inserted: Vec<Vec<std::rc::Rc<Column>>> = vec![Vec::new(); chosen.len()];
        for (slot, &(_, p)) in chosen.iter().enumerate().rev() {
            let partial = &c.partials[p];
            inserted[slot] = partial.columns.iter().filter(|col| taken.insert(col.field.name.clone())).cloned().collect();
            if t.table.note.is_none() {
                t.table.note.clone_from(&partial.table.note);
            }
            if t.table.header_color.is_none() {
                t.table.header_color.clone_from(&partial.table.header_color);
            }
        }
        let inherited = chosen.iter().rev().flat_map(|&(_, p)| &c.partials[p].indexes).map(|i| IndexLine { index: i.index.clone(), line: i.line });
        t.indexes.splice(0..0, inherited.collect::<Vec<_>>());
        t.table.partials = chosen.iter().map(|&(_, p)| c.partials[p].table.name.clone()).collect();
        t.table.partials.sort();
        let mut injected = Vec::new();
        let mut merged = Vec::new();
        let own = std::mem::take(&mut t.columns);
        let mut next = 0;
        for i in 0..=own.len() {
            while next < chosen.len() && chosen[next].0 == i {
                injected.extend(inserted[next].iter().cloned());
                merged.extend(inserted[next].iter().cloned());
                next += 1;
            }
            merged.extend(own.get(i).cloned());
        }
        t.columns = merged;
        injected_all.push(injected);
    }
    Ok(injected_all)
}

#[derive(Default)]
struct Refs {
    list: Vec<Ref>,
    pairs: HashSet<(Vec<(usize, usize)>, Vec<(usize, usize)>)>,
}

impl Refs {
    fn key(a: (usize, &[usize]), b: (usize, &[usize])) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
        let ids = |(t, cols): (usize, &[usize])| {
            let mut v: Vec<_> = cols.iter().map(|&c| (t, c)).collect();
            v.sort_unstable();
            v
        };
        let (a, b) = (ids(a), ids(b));
        if a <= b { (a, b) } else { (b, a) }
    }

    fn claim(&mut self, a: (usize, &[usize]), b: (usize, &[usize]), line: usize) -> Result<()> {
        let key = Self::key(a, b);
        if key.0 == key.1 {
            return fail(line, "both ends of a ref are the same");
        }
        if !self.pairs.insert(key) {
            return fail(line, "a ref with the same ends already exists");
        }
        Ok(())
    }
}

fn end(c: &Collected, table: usize, columns: &[usize], relation: &'static str) -> Endpoint {
    let t = &c.tables[table];
    Endpoint { schema: t.table.schema.clone(), table: t.table.name.clone(), fields: columns.iter().map(|&i| t.columns[i].field.name.clone()).collect(), relation }
}

fn standalone_ref(element: &Element, c: &Collected, names: &Names, refs: &mut Refs) -> Result<()> {
    let (fields, children) = lines(element);
    no_children(element, &children)?;
    let [line] = fields[..] else { return fail(element.line, "a Ref holds exactly one relationship") };
    let Node::Infix(op, left, right) = &line.callee else { return fail(line.line, "a Ref must join two columns") };
    let Some((left_multiplicity, right_multiplicity)) = multiplicity(op) else { return fail(line.line, "a Ref must join two columns") };
    let (lt, lc) = names.endpoint(left, None, line.line)?;
    let (rt, rc) = names.endpoint(right, None, line.line)?;
    if lc.len() != rc.len() {
        return fail(line.line, "the two ends have a different number of columns");
    }
    let mut out = Ref { name: element.name.as_ref().and_then(variable).map(str::to_string), ..Ref::default() };
    let list = match line.args.as_slice() {
        [] => None,
        [Node::List(l)] => Some(l.as_slice()),
        _ => return fail(line.line, "unexpected text after a Ref"),
    };
    Settings::new(list)?.each(|name, attr, n| {
        let value = attr.value.as_ref();
        match name {
            "delete" | "update" => {
                once(name, attr, n)?;
                let policy = words_or_variable(value).filter(|p| !matches!(value, Some(Node::Quoted(_))) && matches!(p.to_ascii_lowercase().as_str(), "cascade" | "no action" | "set null" | "set default" | "restrict"));
                let Some(policy) = policy else { return fail(attr.line, format!("invalid `{name}` action")) };
                if name == "delete" {
                    out.on_delete = Some(policy);
                } else {
                    out.on_update = Some(policy);
                }
                Ok(())
            }
            "color" => once(name, attr, n).and_then(|()| if hex_color(value).is_some() { Ok(()) } else { fail(attr.line, "`color` must be a colour") }),
            "note" => once(name, attr, n).and_then(|()| if quoted(value).is_some() { Ok(()) } else { fail(attr.line, "`note` must be a string") }),
            "inactive" => once(name, attr, n).and_then(|()| without_value(name, attr)),
            _ => custom_setting(name, attr, n),
        }
    })?;
    refs.claim((lt, &lc), (rt, &rc), line.line)?;
    out.endpoints = vec![end(c, lt, &lc, left_multiplicity), end(c, rt, &rc, right_multiplicity)];
    refs.list.push(out);
    Ok(())
}

fn inline_ref(c: &Collected, names: &Names, refs: &mut Refs, table: usize, column: usize, r: &InlineRef, injected: bool) -> Result<()> {
    let (target, target_columns) = names.endpoint(&r.target, Some(table), r.line)?;
    if target_columns.len() != 1 {
        return fail(r.line, "an inline ref points at one column");
    }
    let Some((own, other)) = multiplicity(&r.op) else { return Ok(()) };
    let own_columns = [column];
    if injected {
        let key = Refs::key((table, &own_columns), (target, &target_columns));
        if key.0 == key.1 {
            return fail(r.line, "both ends of a ref are the same");
        }
        if !refs.pairs.insert(Refs::key((table, &own_columns), (target, &target_columns))) {
            return Ok(());
        }
        refs.list.push(Ref { endpoints: vec![end(c, table, &own_columns, own), end(c, target, &target_columns, other)], ..Ref::default() });
    } else {
        refs.claim((table, &own_columns), (target, &target_columns), r.line)?;
        refs.list.push(Ref { endpoints: vec![end(c, target, &target_columns, other), end(c, table, &own_columns, own)], ..Ref::default() });
    }
    Ok(())
}

fn group(element: &Element, c: &Collected, names: &Names, owned: &mut HashSet<usize>) -> Result<Group> {
    let Some(name) = simple_name(element)? else { return fail(element.line, "a TableGroup needs a name") };
    no_alias(element)?;
    let mut out = Group { name, ..Group::default() };
    Settings::new(element.settings.as_deref())?.each(|name, attr, n| {
        let value = attr.value.as_ref();
        match name {
            "note" => once(name, attr, n).and_then(|()| match quoted(value) {
                Some(s) => {
                    out.note = Some(normalize_note(s));
                    Ok(())
                }
                None => fail(attr.line, "`note` must be a string"),
            }),
            "color" => once(name, attr, n).and_then(|()| match hex_color(value) {
                Some(s) => {
                    out.color = Some(s.to_string());
                    Ok(())
                }
                None => fail(attr.line, "`color` must be a colour"),
            }),
            _ => custom_setting(name, attr, n),
        }
    })?;
    let (fields, children) = block(element)?;
    if let Some(note) = single_note(&children)? {
        out.note = Some(note);
    }
    if let Some(other) = children.iter().find(|e| e.kind != "note") {
        return fail(other.line, format!("`{}` cannot be inside a TableGroup", other.kind));
    }
    for line in fields {
        if !line.args.is_empty() {
            return fail(line.line, "one table per line in a TableGroup");
        }
        let Some(parts) = path(&line.callee) else { return fail(line.line, "invalid table name in a TableGroup") };
        let table = names.table(&parts, line.line)?;
        if !owned.insert(table) {
            return fail(line.line, "a table can be in one TableGroup only, once");
        }
        out.tables.push(Member { schema: c.tables[table].table.schema.clone(), name: c.tables[table].table.name.clone() });
    }
    Ok(out)
}

fn enum_value_exists(enums: &[(Enum, usize)], parts: &[String], line: usize) -> Result<()> {
    let [before @ .., name, value] = parts else { return Ok(()) };
    let schema = before.first().filter(|s| *s != "public");
    match enums.iter().find(|(e, _)| e.name == *name && e.schema.as_ref() == schema) {
        Some((e, _)) if e.values.iter().any(|v| v.name == *value) => Ok(()),
        Some(_) => fail(line, format!("enum `{name}` has no value `{value}`")),
        None => fail(line, format!("enum `{name}` does not exist")),
    }
}

fn record_value(n: &Node, enums: &[(Enum, usize)], line: usize) -> Result<()> {
    let simple = match n {
        Node::Empty | Node::Str(_) | Node::Quoted(_) | Node::Func(_) => true,
        Node::Ident(s) => matches!(s.to_ascii_lowercase().as_str(), "true" | "false" | "null"),
        Node::Infix(op, ..) if op == "." => match path(n) {
            Some(parts) => return enum_value_exists(enums, &parts, line),
            None => false,
        },
        other => signed_number(other).is_some(),
    };
    if simple { Ok(()) } else { fail(line, "records hold only simple values") }
}

fn records(element: &Element, inside: Option<usize>, c: &Collected, names: &Names) -> Result<usize> {
    no_alias(element)?;
    Settings::new(element.settings.as_deref())?.each(|name, attr, n| {
        if name != "example" {
            return fail(attr.line, format!("unknown records setting `{name}`"));
        }
        once(name, attr, n).and_then(|()| without_value(name, attr))
    })?;
    let variables = |n: &Node| -> Option<Vec<String>> {
        let Node::Tuple(items) = n else { return None };
        items.iter().map(|i| variable(i).map(str::to_string)).collect()
    };
    let (table, columns) = match (inside, &element.name) {
        (Some(t), None) => (t, Vec::new()),
        (Some(t), Some(n)) => match variables(n) {
            Some(columns) => (t, columns),
            None => return fail(element.line, "records in a table take only a column list"),
        },
        (None, Some(Node::Call(callee, tuple))) => match (path(callee), variables(tuple)) {
            (Some(parts), Some(columns)) => (names.table(&parts, element.line)?, columns),
            _ => return fail(element.line, "top-level records are `table(columns)`"),
        },
        (None, _) => return fail(element.line, "top-level records are `table(columns)`"),
    };
    let mut seen = HashSet::new();
    for column in &columns {
        let i = names.column(table, column, element.line)?;
        if inside.is_none() && !seen.insert(i) {
            return fail(element.line, "a column is listed twice in records");
        }
    }
    let (rows, children) = lines(element);
    no_children(element, &children)?;
    let width = if element.name.is_none() || columns.is_empty() { c.tables[table].columns.len() } else { columns.len() };
    for row in rows {
        let found = match &row.callee {
            Node::Comma(values) => values.len(),
            _ => 1,
        };
        if found != width {
            return fail(row.line, format!("expected {width} values but got {found}"));
        }
        if !row.args.is_empty() {
            return fail(row.line, "invalid record row");
        }
        match &row.callee {
            Node::Comma(values) => {
                for v in values {
                    record_value(v, &c.enums, row.line)?;
                }
            }
            v => record_value(v, &c.enums, row.line)?,
        }
    }
    Ok(table)
}

fn dep(element: &Element, names: &Names, seen: &mut HashSet<((usize, String), (usize, String))>) -> Result<()> {
    let header = Settings::new(element.settings.as_deref())?;
    let (fields, children) = lines(element);
    let mut keys: HashSet<String> = header.0.iter().map(|(name, _)| name.clone()).collect();
    for line in &fields {
        let list = line.args.iter().find_map(|a| match a {
            Node::List(l) => Some(l.as_slice()),
            _ => None,
        });
        for (name, _) in Settings::new(list)?.0 {
            if !keys.insert(name) {
                return fail(line.line, "a Dep setting can only appear once");
            }
        }
    }
    for child in &children {
        if !keys.insert(child.kind.clone()) {
            return fail(child.line, "a Dep setting can only appear once");
        }
        if child.kind == "note" {
            inner_note(child)?;
        } else {
            custom_element(child, false)?;
        }
    }
    let resolve = |node: &Node, line: usize| -> Result<(usize, String)> {
        if let Some(parts) = path(node) {
            if let Ok(t) = names.table(&parts, line) {
                return Ok((t, String::new()));
            }
        }
        let (t, columns) = names.endpoint(node, None, line)?;
        Ok((t, format!("{columns:?}")))
    };
    let mut block_shape = None;
    for line in fields {
        let Node::Infix(op, left, right) = &line.callee else { return fail(line.line, "a Dep must join two ends") };
        if !matches!(op.as_str(), "->" | "<-") {
            return fail(line.line, "a Dep uses `->` or `<-`");
        }
        let (mut from, mut to) = (resolve(left, line.line)?, resolve(right, line.line)?);
        if op == "<-" {
            std::mem::swap(&mut from, &mut to);
        }
        if from == to && !from.1.is_empty() {
            return fail(line.line, "a column cannot depend on itself");
        }
        let shape = (from.1.is_empty(), to.0);
        if *block_shape.get_or_insert(shape) != shape {
            return fail(line.line, "the edges of a Dep block are at one level and lead to one table");
        }
        if !seen.insert((from, to)) {
            return fail(line.line, "a Dep with the same ends already exists");
        }
    }
    Ok(())
}

fn exported(raw: &Field, enums: &[(Enum, usize)]) -> Field {
    let mut out = raw.clone();
    if let Some(schema) = &raw.type_schema {
        let own = Some(schema).filter(|s| *s != "public");
        if !enums.iter().any(|(e, _)| e.name == raw.ty && e.schema.as_ref() == own) {
            out.ty = format!("{schema}.{}", raw.ty);
        }
        out.type_schema = own.cloned();
    }
    out
}

fn metadata(element: &Element, tables: &mut [Draft], names: &Names, groups: &mut [Group], notes: &mut [StickyNote], deps: &[&Element], refs: &[&Element]) -> Result<()> {
    let (Some(kind), Some(name)) = (&element.target, &element.name) else { return fail(element.line, "Metadata needs a target kind and name") };
    let Some(parts) = path(name) else { return fail(element.line, "invalid Metadata target") };
    let (fields, children) = lines(element);
    if !fields.is_empty() {
        return fail(element.line, "Metadata takes `key: value` lines");
    }
    let mut note = None;
    let mut header_color = None;
    let mut color = None;
    let mut keys = HashSet::new();
    for child in children {
        if !keys.insert(child.kind.as_str()) {
            return fail(child.line, "duplicate Metadata field");
        }
        let Body::Line(line) = &child.body else {
            if child.kind == "note" {
                note = Some(inner_note(child)?);
                continue;
            }
            return fail(child.line, "Metadata takes `key: value` lines");
        };
        let value = Some(&line.callee).filter(|_| line.args.is_empty());
        match child.kind.as_str() {
            "note" => {
                let Some(s) = quoted(value) else { return fail(child.line, "`note` must be a string") };
                note = Some(normalize_note(s));
            }
            "headercolor" | "color" => {
                let Some(c) = hex_color(value) else { return fail(child.line, "`color` must be a colour") };
                let slot = if child.kind == "color" { &mut color } else { &mut header_color };
                *slot = Some(c.to_string());
            }
            _ => {
                if !is_metadata_value(value) {
                    return fail(child.line, "a metadata value is a string, number, boolean or colour");
                }
            }
        }
    }
    let missing = || fail(element.line, "the Metadata target does not exist");
    match kind.as_str() {
        "table" => {
            let t = &mut tables[names.table(&parts, element.line)?].table;
            if note.is_some() {
                t.note = note;
            }
            if header_color.is_some() {
                t.header_color = header_color;
            }
        }
        "column" => {
            let [table @ .., column] = parts.as_slice() else { return missing() };
            let t = names.table(table, element.line)?;
            let j = names.column(t, column, element.line)?;
            if note.is_some() {
                std::rc::Rc::make_mut(&mut tables[t].columns[j]).field.note = note;
            }
        }
        "tablegroup" => {
            let Some(g) = groups.iter_mut().find(|g| parts == [g.name.clone()]) else { return missing() };
            if note.is_some() {
                g.note = note;
            }
            if color.is_some() {
                g.color = color;
            }
        }
        "note" => {
            if !notes.iter().any(|n| parts == [n.name.clone()]) {
                return missing();
            }
        }
        "ref" | "dep" => {
            let named = if kind == "ref" { refs } else { deps };
            if !named.iter().any(|d| d.name.as_ref().and_then(variable).is_some_and(|n| parts == [n])) {
                return missing();
            }
        }
        _ => return fail(element.line, "unknown Metadata target kind"),
    }
    Ok(())
}

fn diagram_views(views: &[&Element], names: &Names, notes: &[StickyNote], groups: &[Group]) -> Result<()> {
    let mut view_names = HashSet::new();
    for view in views {
        let Some(view_name) = view.name.as_ref().and_then(variable) else { return fail(view.line, "a DiagramView name must be a single identifier") };
        if !view_names.insert(view_name) {
            return fail(view.line, "a DiagramView with this name already exists");
        }
        let mut seen = HashSet::new();
        for child in lines(view).1 {
            if !matches!(child.kind.as_str(), "tables" | "notes" | "tablegroups" | "schemas") {
                return fail(child.line, format!("unknown DiagramView block `{}`", child.kind));
            }
            for line in block(child)?.0 {
                let mut named = &line.callee;
                while let Node::Prefix(_, inner) = named {
                    named = inner;
                }
                let parts = path(named);
                if (parts.is_some() || matches!(line.callee, Node::Wildcard)) && !seen.insert((child.kind.as_str(), parts.clone())) {
                    return fail(line.line, "listed twice in a DiagramView");
                }
                if matches!(line.callee, Node::Wildcard | Node::Comma(_)) {
                    continue;
                }
                let Some(parts) = parts.filter(|_| line.args.is_empty()) else { return fail(line.line, "a DiagramView lists one name per line") };
                let name = parts.join(".");
                let found = match child.kind.as_str() {
                    "tables" => names.table(&parts, line.line).is_ok(),
                    "notes" => notes.iter().any(|n| n.name == name),
                    "tablegroups" => groups.iter().any(|g| g.name == name),
                    _ => name == "public" || names.schemas.contains(&name),
                };
                if !found {
                    return fail(line.line, format!("`{name}` does not exist"));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn document(program: &[Element]) -> Result<Document> {
    let mut c = collect(program)?;
    for col in c.tables.iter_mut().chain(&mut c.partials).flat_map(|t| &mut t.columns) {
        let split = col.field.ty.find(['[', '(']).unwrap_or(col.field.ty.len());
        let (base, suffix) = col.field.ty.split_at(split);
        if let Some((schema, name)) = c.enum_aliases.get(base).filter(|_| col.field.type_schema.is_none()) {
            let (schema, ty) = (schema.clone(), format!("{name}{suffix}"));
            let col = std::rc::Rc::make_mut(col);
            col.field.type_schema = schema;
            col.field.ty = ty;
        }
    }

    let injected = merge_partials(&mut c)?;

    let mut names = Names { tables: HashMap::new(), schemas: HashSet::new(), columns: Vec::new() };
    for (i, t) in c.tables.iter().enumerate() {
        names.schemas.extend(t.table.schema.clone());
        let keys = std::iter::once((t.table.schema.clone(), t.table.name.clone())).chain(t.table.alias.clone().map(|a| (None, a)));
        for key in keys {
            if names.tables.insert(key.clone(), i).is_some_and(|other| other != i) {
                return fail(t.line, format!("table `{}` already exists", key.1));
            }
        }
        let mut columns = HashMap::new();
        for (j, col) in t.columns.iter().enumerate() {
            if columns.insert(col.field.name.clone(), j).is_some() {
                return fail(col.line, format!("duplicate column `{}`", col.field.name));
            }
        }
        if columns.is_empty() {
            return fail(t.line, "a table must have at least one column");
        }
        names.columns.push(columns);
    }
    let mut seen: HashSet<(Option<String>, String)> = c.enum_aliases.keys().map(|a| (None, a.clone())).collect();
    for (e, line) in &c.enums {
        names.schemas.extend(e.schema.clone());
        if !seen.insert((e.schema.clone(), e.name.clone())) {
            return fail(*line, format!("enum `{}` already exists", e.name));
        }
    }
    let mut seen = HashSet::new();
    for p in &c.partials {
        if !seen.insert(p.table.name.clone()) {
            return fail(p.line, format!("TablePartial `{}` already exists", p.table.name));
        }
        let mut columns = HashSet::new();
        for col in &p.columns {
            if !columns.insert(col.field.name.as_str()) {
                return fail(col.line, format!("duplicate column `{}`", col.field.name));
            }
            if let Some(r) = col.refs.iter().find(|r| variable(&r.target) == Some(&col.field.name)) {
                return fail(r.line, "both ends of a ref are the same");
            }
        }
        for i in &p.indexes {
            check_index_columns(&i.index, i.line, |name| columns.contains(name))?;
        }
    }
    for (t, columns) in c.tables.iter().zip(&names.columns) {
        for i in &t.indexes {
            check_index_columns(&i.index, i.line, |name| columns.contains_key(name))?;
        }
        for col in &t.columns {
            if let Some(parts) = &col.default_path {
                enum_value_exists(&c.enums, parts, col.line)?;
            }
        }
    }

    let mut refs = Refs::default();
    for source in &c.ref_order {
        match *source {
            RefSource::Standalone(element) => standalone_ref(element, &c, &names, &mut refs)?,
            RefSource::Table(t) => {
                for (j, col) in c.tables[t].columns.iter().enumerate() {
                    if injected[t].iter().any(|i| std::rc::Rc::ptr_eq(i, col)) {
                        continue;
                    }
                    for r in &col.refs {
                        inline_ref(&c, &names, &mut refs, t, j, r, false)?;
                    }
                }
            }
        }
    }
    for (t, columns) in injected.iter().enumerate() {
        for col in columns {
            let j = names.columns[t][&col.field.name];
            for r in &col.refs {
                inline_ref(&c, &names, &mut refs, t, j, r, true)?;
            }
        }
    }

    for t in &c.tables {
        let column_deps = t.columns.iter().flat_map(|c| &c.deps);
        for (target, line) in t.deps.iter().chain(column_deps) {
            let Some(parts) = path(target) else { continue };
            if names.table(&parts, *line).is_err() {
                names.endpoint(target, None, *line)?;
            }
        }
    }
    let mut seen_deps = HashSet::new();
    for element in &c.deps {
        dep(element, &names, &mut seen_deps)?;
    }

    let mut owned = HashSet::new();
    let mut group_names = HashSet::new();
    let mut table_groups = Vec::new();
    for element in &c.groups {
        let g = group(element, &c, &names, &mut owned)?;
        if !group_names.insert(g.name.clone()) {
            return fail(element.line, format!("TableGroup `{}` already exists", g.name));
        }
        table_groups.push(g);
    }

    for element in &c.metadata {
        metadata(element, &mut c.tables, &names, &mut table_groups, &mut c.notes, &c.deps, &c.refs)?;
    }

    diagram_views(&c.views, &names, &c.notes, &table_groups)?;

    let mut recorded = HashSet::new();
    for &(element, inside) in &c.records {
        if !recorded.insert(records(element, inside, &c, &names)?) {
            return fail(element.line, "a table can only have one Records block");
        }
    }

    let enums: Vec<(Enum, usize)> = c.enums;
    let tables = c
        .tables
        .into_iter()
        .map(|t| {
            let mut table = t.table;
            table.fields = t.columns.iter().map(|c| exported(&c.field, &enums)).collect();
            table.indexes = t.indexes.into_iter().map(|i| i.index).collect();
            let keys: Vec<Value> = table.fields.iter().filter(|f| f.pk).map(|f| Value { kind: "column", value: f.name.clone() }).collect();
            if keys.len() >= 2 {
                table.indexes.push(Index { columns: keys, pk: true, ..Index::default() });
                for f in &mut table.fields {
                    f.pk = false;
                }
            }
            table
        })
        .collect();
    Ok(Document { tables, enums: enums.into_iter().map(|(e, _)| e).collect(), refs: refs.list, table_groups, notes: c.notes, project: c.project.filter(|p| p.name.is_some() || p.database_type.is_some() || p.note.is_some()) })
}

fn check_index_columns(index: &Index, line: usize, exists: impl Fn(&str) -> bool) -> Result<()> {
    let mut seen = HashSet::new();
    for column in index.columns.iter().filter(|c| c.kind == "column") {
        if !exists(&column.value) {
            return fail(line, format!("no column named `{}` for the index", column.value));
        }
        if !seen.insert(column.value.as_str()) {
            return fail(line, format!("column `{}` appears twice in the index", column.value));
        }
    }
    Ok(())
}
