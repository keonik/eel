//! The C4 model as Mermaid 13's builder (`diagram-c4/src/parser/build.ts`, which is Mermaid 12's
//! `c4Db`) makes it, statement by statement: what each macro's arguments set, by slot or by
//! name, and the merges of a later statement with the same alias. Aliases and relation pairs are
//! indexed by hash map, so each statement costs the same however many came before.

use std::collections::HashMap;

use serde::Serialize;

use super::lex::{ELEMENT_KINDS, REL_KINDS};
use crate::shared::yaml::is_js_space;

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// a macro argument as written: positional, or `$name="value"`
#[derive(Clone, Debug)]
pub(crate) struct Arg {
    pub name: Option<String>,
    /// trimmed
    pub value: String,
    /// a quoted markdown string
    pub markdown: bool,
}

/// a name Mermaid keeps because no field takes it
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Extra {
    pub name: String,
    pub value: String,
}

/// the text fields every element, boundary and relation can carry
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub descr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub techn: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sprite: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadowing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend_sprite: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_color: Option<String>,
    /// the fields set from a markdown string
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<Vec<String>>,
    pub extra: Vec<Extra>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub alias: String,
    pub kind: &'static str,
    /// the index of the boundary it is in, -1 at the top level
    pub parent: i64,
    #[serde(flatten)]
    pub f: Fields,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Boundary {
    pub alias: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_kind: Option<&'static str>,
    pub parent: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<&'static str>,
    #[serde(flatten)]
    pub f: Fields,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    pub kind: String,
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "ser_num")]
    pub offset_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "ser_num")]
    pub offset_y: Option<f64>,
    #[serde(flatten)]
    pub f: Fields,
}

/// a whole number as JSON prints it
fn ser_num<S: serde::Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(f) if f.fract() == 0.0 && f.abs() < 9.0e18 => s.serialize_i64(*f as i64),
        Some(f) => s.serialize_f64(*f),
        None => s.serialize_none(),
    }
}

/// What [`parse`](super::parse) returns: the same model as Mermaid's `prepare()` (minus AST ids,
/// warnings and source ranges).
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    /// the header: `C4Context`, `C4Container`, `C4Component`, `C4Dynamic` or `C4Deployment`
    pub c4_type: String,
    pub elements: Vec<Element>,
    pub boundaries: Vec<Boundary>,
    pub relations: Vec<Relation>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "ser_num")]
    pub shape_in_row: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "ser_num")]
    pub boundary_in_row: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Item {
    Element(usize),
    Boundary(usize),
    Relation(usize),
}

impl Item {
    fn index(self) -> usize {
        match self {
            Item::Element(i) | Item::Boundary(i) | Item::Relation(i) => i,
        }
    }
}

/// `parseInt(text)` as `c4Db` called it (no radix: `0x10` reads 16); NaN when there are no digits
pub(crate) fn to_int(text: &str) -> f64 {
    let t = text.trim_start_matches(is_js_space);
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, t) = if t.len() >= 2 && (t.starts_with("0x") || t.starts_with("0X")) { (16u32, &t[2..]) } else { (10, t) };
    let mut v = 0f64;
    let mut any = false;
    for c in t.chars() {
        match c.to_digit(radix) {
            Some(d) => {
                v = v * radix as f64 + d as f64;
                any = true;
            }
            None => break,
        }
    }
    if !any {
        return f64::NAN;
    }
    // -0 prints as 0
    if neg && v != 0.0 { -v } else { v }
}

/// the names no field takes at the end of a macro's statement
#[derive(Clone, Copy)]
pub(crate) enum Last {
    None,
    Element,
    Boundary,
    Node,
    Relation,
}

impl Last {
    fn has(self, name: &str) -> bool {
        match self {
            Last::None => false,
            Last::Element => matches!(name, "typeC4Shape" | "parentBoundary" | "wrap"),
            Last::Boundary => matches!(name, "parentBoundary" | "wrap"),
            Last::Node => matches!(name, "parentBoundary" | "wrap" | "nodeType"),
            Last::Relation => name == "wrap",
        }
    }
}

#[derive(PartialEq, Eq)]
enum Route {
    Offset,
    Structure,
    Again,
    Field,
    Extra,
}

const ELEMENT_FIELDS: [&str; 14] = ["label", "descr", "techn", "type", "sprite", "tags", "link", "bgColor", "fontColor", "borderColor", "shadowing", "shape", "legendText", "legendSprite"];
const RELATION_FIELDS: [&str; 8] = ["label", "descr", "techn", "sprite", "tags", "link", "textColor", "lineColor"];

fn name_route(item: Item, name: &str, last: Last) -> Route {
    let rel = matches!(item, Item::Relation(_));
    if rel && matches!(name, "offsetX" | "offsetY") {
        return Route::Offset;
    }
    let structural = match item {
        Item::Element(_) => matches!(name, "alias" | "parentBoundary" | "typeC4Shape" | "wrap"),
        Item::Boundary(_) => matches!(name, "alias" | "parentBoundary" | "nodeType" | "wrap"),
        Item::Relation(_) => matches!(name, "type" | "from" | "to" | "wrap"),
    };
    if structural {
        return if last.has(name) { Route::Again } else { Route::Structure };
    }
    if (if rel { &RELATION_FIELDS[..] } else { &ELEMENT_FIELDS[..] }).contains(&name) { Route::Field } else { Route::Extra }
}

impl Fields {
    fn get_mut(&mut self, name: &str) -> Option<&mut Option<String>> {
        Some(match name {
            "descr" => &mut self.descr,
            "techn" => &mut self.techn,
            "type" => &mut self.r#type,
            "sprite" => &mut self.sprite,
            "tags" => &mut self.tags,
            "link" => &mut self.link,
            "bgColor" => &mut self.bg_color,
            "fontColor" => &mut self.font_color,
            "borderColor" => &mut self.border_color,
            "shadowing" => &mut self.shadowing,
            "shape" => &mut self.shape,
            "legendText" => &mut self.legend_text,
            "legendSprite" => &mut self.legend_sprite,
            "textColor" => &mut self.text_color,
            "lineColor" => &mut self.line_color,
            _ => return None,
        })
    }

    fn put(&mut self, name: &str, value: &str) {
        if name == "label" {
            self.label = value.to_string();
        } else if let Some(slot) = self.get_mut(name) {
            *slot = Some(value.to_string());
        }
    }

    /// field `name` was just set from `arg` (None: from no argument): listed in `markdown` when
    /// `arg` is a quoted markdown string, else no longer
    fn mark(&mut self, name: &str, arg: Option<&Arg>) {
        let md = arg.is_some_and(|a| a.markdown);
        if self.markdown.is_none() && !md {
            return;
        }
        let mut next: Vec<String> = self.markdown.take().unwrap_or_default().into_iter().filter(|f| f != name).collect();
        if md {
            next.push(name.to_string());
        }
        self.markdown = if next.is_empty() { None } else { Some(next) };
    }

    fn set_extra(&mut self, name: &str, value: &str) {
        match self.extra.iter_mut().find(|e| e.name == name) {
            Some(e) => e.value = value.to_string(),
            None => self.extra.push(Extra { name: name.to_string(), value: value.to_string() }),
        }
    }
}

/// a slot of a macro's argument list
#[derive(Clone, Copy)]
pub(crate) struct Slot {
    pub name: &'static str,
    /// kept as an empty string when left out
    pub blank: bool,
    /// read and ignored
    pub dropped: bool,
}

const fn slot(name: &'static str) -> Slot {
    Slot { name, blank: false, dropped: false }
}
const fn blank(name: &'static str) -> Slot {
    Slot { name, blank: true, dropped: false }
}

pub(crate) const ELEMENT_SLOTS: [Slot; 6] = [slot("alias"), slot("label"), blank("descr"), slot("sprite"), slot("tags"), slot("link")];
pub(crate) const TECHN_SLOTS: [Slot; 7] = [slot("alias"), slot("label"), blank("techn"), blank("descr"), slot("sprite"), slot("tags"), slot("link")];
const BOUNDARY_SLOTS: [Slot; 5] = [slot("alias"), slot("label"), slot("type"), slot("tags"), slot("link")];
const NODE_SLOTS: [Slot; 7] = [slot("alias"), slot("label"), slot("type"), blank("descr"), Slot { name: "sprite", blank: false, dropped: true }, slot("tags"), slot("link")];
const REL_SLOTS: [Slot; 8] = [slot("from"), slot("to"), slot("label"), blank("techn"), blank("descr"), slot("sprite"), slot("tags"), slot("link")];
const ELEMENT_STYLE_SLOTS: [Slot; 10] = [slot("elementName"), slot("bgColor"), slot("fontColor"), slot("borderColor"), slot("shadowing"), slot("shape"), slot("sprite"), slot("techn"), slot("legendText"), slot("legendSprite")];
const REL_STYLE_SLOTS: [Slot; 6] = [slot("from"), slot("to"), slot("textColor"), slot("lineColor"), slot("offsetX"), slot("offsetY")];

/// how a boundary macro reads its arguments
#[derive(Clone, Copy)]
pub(crate) struct BoundaryMacro {
    pub r#type: &'static str,
    pub splice: Option<&'static str>,
    pub node_kind: Option<&'static str>,
}

pub(crate) struct Builder {
    pub elements: Vec<Element>,
    pub boundaries: Vec<Boundary>,
    pub relations: Vec<Relation>,
    pub shape_in_row: Option<f64>,
    pub boundary_in_row: Option<f64>,
    pub top_direction: Option<&'static str>,
    element_index: HashMap<String, usize>,
    boundary_index: HashMap<String, usize>,
    relation_index: HashMap<String, HashMap<String, Vec<usize>>>,
}

impl Builder {
    pub fn new() -> Self {
        Builder {
            elements: vec![],
            boundaries: vec![],
            relations: vec![],
            shape_in_row: None,
            boundary_in_row: None,
            top_direction: None,
            element_index: HashMap::new(),
            boundary_index: HashMap::new(),
            relation_index: HashMap::new(),
        }
    }

    fn fields(&mut self, item: Item) -> &mut Fields {
        match item {
            Item::Element(i) => &mut self.elements[i].f,
            Item::Boundary(i) => &mut self.boundaries[i].f,
            Item::Relation(i) => &mut self.relations[i].f,
        }
    }

    fn set(&mut self, item: Item, name: &str, value: &str, arg: Option<&Arg>, last: Last) {
        match name_route(item, name, last) {
            Route::Again | Route::Offset => {}
            Route::Structure => self.structure(item, name, value),
            Route::Field => {
                let f = self.fields(item);
                f.put(name, value);
                f.mark(name, arg);
            }
            Route::Extra => self.fields(item).set_extra(name, value),
        }
    }

    /// a name for the structure, as Mermaid 12 took it (`bag[key] = value`)
    fn structure(&mut self, item: Item, name: &str, value: &str) {
        match item {
            Item::Relation(i) => {
                if name == "wrap" {
                } else if name == "type" {
                    self.relations[i].kind = value.to_string();
                } else {
                    let from = if name == "from" { value.to_string() } else { self.relations[i].from.clone() };
                    let to = if name == "to" { value.to_string() } else { self.relations[i].to.clone() };
                    self.relation_ends(i, from, to);
                }
            }
            _ if name == "wrap" => {}
            _ if name == "alias" => self.rename(item, value),
            _ if name == "parentBoundary" => {
                let parent = self.boundary_index.get(value).map(|&i| i as i64).or(if value == "global" { Some(-1) } else { None });
                if let Some(p) = parent {
                    self.set_parent(item, p);
                }
            }
            Item::Element(i) => {
                if let Some(k) = ELEMENT_KINDS.iter().find(|k| **k == value) {
                    self.elements[i].kind = k;
                }
            }
            Item::Boundary(i) => {
                if let Some(k) = ["node", "nodeL", "nodeR"].iter().find(|k| **k == value) {
                    self.boundaries[i].node_kind = Some(k);
                }
            }
        }
    }

    fn rename(&mut self, item: Item, alias: &str) {
        let idx = item.index();
        let (old, index) = match item {
            Item::Element(i) => (self.elements[i].alias.clone(), &mut self.element_index),
            Item::Boundary(i) => (self.boundaries[i].alias.clone(), &mut self.boundary_index),
            Item::Relation(_) => return,
        };
        if index.get(&old) == Some(&idx) {
            index.remove(&old);
        }
        match index.get(alias) {
            Some(&other) if other <= idx => {}
            _ => {
                index.insert(alias.to_string(), idx);
            }
        }
        match item {
            Item::Element(i) => self.elements[i].alias = alias.to_string(),
            Item::Boundary(i) => self.boundaries[i].alias = alias.to_string(),
            Item::Relation(_) => {}
        }
    }

    fn set_parent(&mut self, item: Item, parent: i64) {
        match item {
            Item::Element(i) => self.elements[i].parent = parent,
            Item::Boundary(i) => self.boundaries[i].parent = parent,
            Item::Relation(_) => {}
        }
    }

    fn between(&mut self, from: &str, to: &str) -> &mut Vec<usize> {
        self.relation_index.entry(from.to_string()).or_default().entry(to.to_string()).or_default()
    }

    /// a relation's ends, re-indexed: it is found by the new pair from now on
    fn relation_ends(&mut self, i: usize, from: String, to: String) {
        let (of, ot) = (self.relations[i].from.clone(), self.relations[i].to.clone());
        let old = self.between(&of, &ot);
        if let Some(was) = old.iter().position(|&x| x == i) {
            old.remove(was);
        }
        self.relations[i].from = from.clone();
        self.relations[i].to = to.clone();
        let next = self.between(&from, &to);
        let at = next.iter().position(|&o| o > i).unwrap_or(next.len());
        next.insert(at, i);
    }

    /// a named argument: on a relation an offset is a number; any other name sets its field
    fn named(&mut self, item: Item, arg: &Arg, last: Last) {
        let name = arg.name.as_deref().unwrap_or("");
        if name_route(item, name, last) == Route::Offset {
            if let Item::Relation(i) = item {
                self.offset(i, name, &arg.value);
                return;
            }
        }
        self.set(item, name, &arg.value, Some(arg), last);
    }

    /// an offset as Mermaid 12's renderer read it, 0 when it is not a number
    fn offset(&mut self, i: usize, field: &str, text: &str) {
        let n = to_int(text);
        let n = if n.is_nan() { 0.0 } else { n };
        if field == "offsetX" {
            self.relations[i].offset_x = Some(n);
        } else {
            self.relations[i].offset_y = Some(n);
        }
    }

    /// the label slot: positional text, empty when left out, a named argument moved
    fn label(&mut self, item: Item, arg: Option<&Arg>, last: Last) {
        {
            let f = self.fields(item);
            f.label.clear();
            f.mark("label", None);
        }
        let Some(arg) = arg else { return };
        if arg.name.is_none() {
            let f = self.fields(item);
            f.label = arg.value.clone();
            f.mark("label", Some(arg));
        } else {
            self.named(item, arg, last);
        }
    }

    fn text(&mut self, item: Item, field: &str, arg: Option<&Arg>, last: Last) {
        match arg {
            None => {
                if let Some(slot) = self.fields(item).get_mut(field) {
                    slot.get_or_insert_with(String::new);
                }
            }
            Some(_) => self.slot(item, field, arg, last),
        }
    }

    fn slot(&mut self, item: Item, field: &str, arg: Option<&Arg>, last: Last) {
        let Some(arg) = arg else { return };
        if arg.name.is_none() {
            let f = self.fields(item);
            f.put(field, &arg.value);
            f.mark(field, Some(arg));
        } else {
            self.named(item, arg, last);
        }
    }

    /// `Some("")` when there is no argument, the value of a positional one, None for a named one
    fn alias_of(arg: Option<&Arg>) -> Option<String> {
        match arg {
            None => Some(String::new()),
            Some(a) if a.name.is_none() => Some(a.value.clone()),
            _ => None,
        }
    }

    fn rest(&mut self, item: Item, args: &[Arg], slots: &[Slot], from: usize, to: Option<usize>, last: Last) {
        for k in from..to.unwrap_or(slots.len()) {
            let Some(s) = slots.get(k) else { break };
            if s.dropped {
                continue;
            }
            if s.blank {
                self.text(item, s.name, args.get(k), last);
            } else {
                self.slot(item, s.name, args.get(k), last);
            }
        }
    }

    pub fn element(&mut self, kind: &'static str, techn: bool, args: &[Arg], parent: i64) {
        let written = Self::alias_of(args.first());
        let alias = written.clone().unwrap_or_default();
        let found = written.as_ref().and_then(|_| self.element_index.get(&alias).copied());
        let i = match found {
            Some(i) => i,
            None => {
                let i = self.elements.len();
                self.elements.push(Element { alias: alias.clone(), kind, parent: -1, f: Fields::default() });
                if written.is_some() {
                    self.element_index.insert(alias, i);
                }
                i
            }
        };
        let item = Item::Element(i);
        let (slots, last) = (if techn { &TECHN_SLOTS[..] } else { &ELEMENT_SLOTS[..] }, Last::Element);
        if written.is_none() {
            if let Some(a) = args.first() {
                self.named(item, a, last);
            }
        }
        self.label(item, args.get(1), last);
        self.rest(item, args, slots, 2, None, last);
        self.elements[i].kind = kind;
        self.set_parent(item, parent);
    }

    /// a boundary or deployment node; returns its index (the parent of the statements in its braces)
    pub fn boundary(&mut self, m: BoundaryMacro, args: &[Arg], parent: i64) -> usize {
        let mut args = args.to_vec();
        if let Some(s) = m.splice {
            let at = 2.min(args.len());
            args.insert(at, Arg { name: None, value: s.to_string(), markdown: false });
        }
        let (slots, last) = if m.node_kind.is_none() { (&BOUNDARY_SLOTS[..], Last::Boundary) } else { (&NODE_SLOTS[..], Last::Node) };
        let name = Self::alias_of(args.first());
        let alias = name.clone().unwrap_or_default();
        let found = name.as_ref().and_then(|_| self.boundary_index.get(&alias).copied());
        let i = match found {
            Some(i) => i,
            None => {
                let i = self.boundaries.len();
                self.boundaries.push(Boundary { alias: alias.clone(), node_kind: None, parent: -1, direction: None, f: Fields::default() });
                if name.is_some() {
                    self.boundary_index.insert(alias, i);
                }
                i
            }
        };
        let item = Item::Boundary(i);
        if name.is_none() {
            if let Some(a) = args.first() {
                self.named(item, a, last);
            }
        }
        self.label(item, args.get(1), last);
        if args.get(2).is_none() {
            let f = self.fields(item);
            f.r#type = Some(m.r#type.to_string());
            f.mark("type", None);
        }
        self.rest(item, &args, slots, 2, None, last);
        if let Some(k) = m.node_kind {
            self.boundaries[i].node_kind = Some(k);
        }
        self.set_parent(item, parent);
        i
    }

    pub fn relation(&mut self, kind: &str, args: &[Arg]) {
        if args.len() < 3 {
            return;
        }
        let from_w = Self::alias_of(args.first());
        let to_w = Self::alias_of(args.get(1));
        let from = from_w.clone().unwrap_or_default();
        let to = to_w.clone().unwrap_or_default();
        let known = from_w.is_some() && to_w.is_some();
        let i = self.relations.len();
        self.relations.push(Relation { kind: kind.to_string(), from: from.clone(), to: to.clone(), offset_x: None, offset_y: None, f: Fields::default() });
        if known {
            self.between(&from, &to).push(i);
        }
        let item = Item::Relation(i);
        let last = Last::Relation;
        if from_w.is_none() {
            self.named(item, &args[0], last);
        }
        if to_w.is_none() {
            self.named(item, &args[1], last);
        }
        self.label(item, args.get(2), last);
        self.rest(item, args, &REL_SLOTS, 3, None, last);
    }

    pub fn element_style(&mut self, args: &[Arg]) {
        let Some(target) = args.first() else { return };
        if target.name.is_some() {
            return;
        }
        let item = if let Some(&i) = self.element_index.get(&target.value) {
            Item::Element(i)
        } else if let Some(&j) = self.boundary_index.get(&target.value) {
            Item::Boundary(j)
        } else {
            return;
        };
        self.rest(item, args, &ELEMENT_STYLE_SLOTS, 1, None, Last::None);
    }

    pub fn rel_style(&mut self, args: &[Arg]) {
        let (Some(from), Some(to)) = (args.first(), args.get(1)) else { return };
        if from.name.is_some() || to.name.is_some() {
            return;
        }
        let list: Vec<usize> = self.relation_index.get(&from.value).and_then(|m| m.get(&to.value)).cloned().unwrap_or_default();
        for i in list {
            let item = Item::Relation(i);
            self.rest(item, args, &REL_STYLE_SLOTS, 2, Some(4), Last::None);
            for k in 4..REL_STYLE_SLOTS.len() {
                let Some(arg) = args.get(k) else { continue };
                match &arg.name {
                    Some(n) if !matches!(n.as_str(), "offsetX" | "offsetY") => self.named(item, arg, Last::None),
                    Some(n) => self.offset(i, n, &arg.value),
                    None => self.offset(i, REL_STYLE_SLOTS[k].name, &arg.value),
                }
            }
        }
    }

    pub fn layout(&mut self, args: &[Arg]) {
        let value = |a: Option<&Arg>| match a {
            None => f64::NAN,
            Some(a) if a.name.as_deref() == Some("__proto__") => f64::NAN,
            Some(a) => to_int(&a.value),
        };
        let (shapes, bounds) = (value(args.first()), value(args.get(1)));
        if shapes >= 1.0 {
            self.shape_in_row = Some(shapes);
        }
        if bounds >= 1.0 {
            self.boundary_in_row = Some(bounds);
        }
    }

    pub fn direction(&mut self, index: i64, dir: &'static str) {
        if index < 0 {
            self.top_direction = Some(dir);
        } else if let Some(b) = self.boundaries.get_mut(index as usize) {
            b.direction = Some(dir);
        }
    }

    /// a relation whose end names no element or boundary is an error
    pub fn check_ends(&self) -> Result<(), String> {
        let known = |a: &str| self.element_index.contains_key(a) || self.boundary_index.contains_key(a);
        for r in &self.relations {
            if !known(&r.from) || !known(&r.to) {
                return Err(format!("C4 rel \"{}\" -> \"{}\" references an unknown shape or boundary", r.from, r.to));
            }
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn rel_kind(i: u8) -> &'static str {
        REL_KINDS[i as usize]
    }
}
