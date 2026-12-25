use crate::parse::{Attr, Card, Entity, Model, Rel};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

const COMMENT_CHARS: usize = 60;
const LABEL_CHARS: usize = 40;

#[derive(Default)]
struct Type<'a> {
    keyword: &'static str,
    fields: Vec<&'a Value>,
    interfaces: Vec<&'a str>,
    members: Vec<&'a str>,
    values: Vec<&'a str>,
}

fn name(node: &Value) -> &str {
    node["name"]["value"].as_str().unwrap_or_default()
}

fn list<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn printed(kind: &Value) -> String {
    match kind["kind"].as_str() {
        Some("NonNullType") => format!("{}!", printed(&kind["type"])),
        Some("ListType") => format!("[{}]", printed(&kind["type"])),
        _ => name(kind).to_string(),
    }
}

fn target(kind: &Value) -> (&str, Card) {
    let required = kind["kind"] == "NonNullType";
    let mut inner = if required { &kind["type"] } else { kind };
    let mut many = false;
    while inner["kind"] == "ListType" || inner["kind"] == "NonNullType" {
        many |= inner["kind"] == "ListType";
        inner = &inner["type"];
    }
    let card = match (many, required) {
        (true, _) => Card::ZeroMany,
        (false, true) => Card::One,
        (false, false) => Card::ZeroOne,
    };
    (name(inner), card)
}

fn shortened(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit - 1).chain(['…']).collect()
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

pub fn model(document: &Value) -> Result<Model, String> {
    let mut order: Vec<&str> = vec![];
    let mut types: HashMap<&str, Type> = HashMap::new();
    let (mut operations, mut directives) = (0, 0);
    for definition in list(document, "definitions") {
        let kind = definition["kind"].as_str().unwrap_or_default();
        let base = kind.trim_end_matches("Definition").trim_end_matches("Extension");
        let keyword = match base {
            "ObjectType" => "type",
            "InterfaceType" => "interface",
            "InputObjectType" => "input",
            "UnionType" => "union",
            "EnumType" => "enum",
            "OperationDefinition" | "Operation" | "Fragment" => {
                operations += 1;
                continue;
            }
            "Directive" => {
                directives += 1;
                continue;
            }
            _ => continue,
        };
        if name(definition).starts_with("__") {
            continue;
        }
        let found = types.entry(name(definition)).or_insert_with(|| {
            order.push(name(definition));
            Type::default()
        });
        found.keyword = keyword;
        found.fields.extend(list(definition, "fields"));
        found.interfaces.extend(list(definition, "interfaces").iter().map(name));
        found.members.extend(list(definition, "types").iter().map(name));
        found.values.extend(list(definition, "values").iter().map(name));
    }

    let drawn: Vec<&str> = order.iter().copied().filter(|n| types[n].keyword != "enum").collect();
    if drawn.is_empty() {
        return Err("the document defines no types to draw (type, interface, input or union)".into());
    }
    let index: HashMap<&str, usize> = drawn.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let mut model = Model::default();
    for (at, type_name) in drawn.iter().enumerate() {
        let found = &types[type_name];
        let mut attrs = vec![];
        let mut links: BTreeMap<(usize, u8), (Card, Vec<&str>)> = BTreeMap::new();
        for field in &found.fields {
            let (to, card) = target(&field["type"]);
            let values = types.get(to).filter(|t| t.keyword == "enum").map(|t| t.values.join(" | "));
            let description = field["description"]["value"].as_str().and_then(|d| d.lines().find(|l| !l.trim().is_empty())).map(str::trim);
            let comment = description.map(str::to_string).or(values).unwrap_or_default();
            attrs.push(Attr { ty: printed(&field["type"]), name: name(field).to_string(), marks: String::new(), comment: shortened(&comment, COMMENT_CHARS) });
            if let Some(&to) = index.get(to) {
                links.entry((to, card as u8)).or_insert((card, vec![])).1.push(name(field));
            }
        }
        for member in &found.members {
            attrs.push(Attr { ty: "member".into(), name: member.to_string(), marks: String::new(), comment: String::new() });
        }
        for ((to, _), (card, fields)) in links {
            model.rels.push(Rel { a: at, b: to, ca: Card::None, cb: card, dashed: false, label: shortened(&fields.join(", "), LABEL_CHARS) });
        }
        for (names, label) in [(&found.interfaces, "implements"), (&found.members, "")] {
            for other in names {
                if let Some(&to) = index.get(other) {
                    model.rels.push(Rel { a: at, b: to, ca: Card::None, cb: Card::Arrow, dashed: true, label: label.to_string() });
                }
            }
        }
        let title = match found.keyword {
            "type" => type_name.to_string(),
            keyword => format!("{type_name} «{keyword}»"),
        };
        model.entities.push(Entity { name: title, attrs, style: Default::default() });
    }
    if operations > 0 {
        model.notes.push(format!("{} not drawn", count(operations, "operation or fragment")));
    }
    if directives > 0 {
        model.notes.push(format!("{} not drawn", count(directives, "directive definition")));
    }
    Ok(model)
}
