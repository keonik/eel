//! The state model and its builder: a port of Mermaid 13's `diagram-state` model builder, which
//! reproduces what Mermaid 12's `StateDB` made of the statements the parser read:
//!
//! 1. `docTranslator`: `[*]` becomes `<scope>_start` or `<scope>_end` (scope: the composite or
//!    region it is written in, `root` at the top level), and the statements of a composite with
//!    `--` are split into regions;
//! 2. `extract`, over the top-level statements only: the state table `classDef`, `class`, `style`
//!    and `click` act on (they do nothing inside composites);
//! 3. `dataFetcher`: the walk over the tree that makes the graph, with one node per state id
//!    across all composites, its descriptions in order and its last parent.
//!
//! Every collection keeps insertion order. A [`Document`] serialized with `serde` is the JSON
//! Mermaid's parser builds (minus AST ids, warnings and source ranges).

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use serde::Serialize;

use crate::shared::yaml::is_js_space;

type R<T> = Result<T, String>;

/// a small fast hasher (FxHash) for the id maps
#[derive(Default)]
pub(crate) struct Fx(u64);
impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
}
pub(crate) type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/// Limits on the diagram, as Mermaid's `Limits`
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// characters (UTF-16 units) of text, front matter and directives included
    pub max_source_length: usize,
    /// transitions a diagram may have
    pub max_edges: usize,
    /// states a diagram may have
    pub max_nodes: usize,
    /// how deep composite states may nest
    pub max_depth: usize,
}

impl Limits {
    /// Mermaid 13's defaults: 50,000 characters, 5,000 transitions, 10,000 states, 100 levels.
    pub const MERMAID: Limits = Limits { max_source_length: 50_000, max_edges: 5_000, max_nodes: 10_000, max_depth: 100 };
    /// No limits (nesting stays bounded by the stack).
    pub const NONE: Limits = Limits { max_source_length: usize::MAX, max_edges: usize::MAX, max_nodes: usize::MAX, max_depth: 1_000 };
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::MERMAID
    }
}

/// One state: a node of the diagram.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct State {
    /// the name as written, or `<scope>_start` / `<scope>_end` for `[*]`
    pub id: String,
    /// `plain`, `choice`, `fork`, `join`, `start`, `end`, `composite` or `embed`
    pub kind: &'static str,
    /// the label lines as written (`state "…" as X`, `X : …`); empty: the label is the id
    pub descriptions: Vec<String>,
    /// the indexes in `descriptions` written as a markdown string
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<Vec<usize>>,
    /// the composite or region it is drawn in
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// classes from `class` and `:::` (top-level statements only)
    pub classes: Vec<String>,
    /// styles from `style` statements (top level only)
    pub styles: Vec<String>,
    /// a composite's `direction`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<&'static str>,
    /// an embedded diagram block's title
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// a folded block (`id@{ view: collapsed }`)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
}

/// A concurrency region: the part of a composite between `--` separators.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Region {
    /// `<composite>:region<k>`
    pub id: String,
    /// the composite
    pub parent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Transition {
    /// `edge<n>`
    pub id: String,
    pub from: String,
    pub to: String,
    /// the text after `:`; empty for none
    pub label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Note {
    /// the state it is attached to
    pub target: String,
    /// `left` or `right`
    pub side: &'static str,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Class {
    pub id: String,
    pub styles: Vec<String>,
    /// `color` attributes, read as the label's `fill`
    #[serde(rename = "textStyles")]
    pub text_styles: Vec<String>,
}

/// `click <state> "url" "tooltip"` / `click <state> href "url"`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Link {
    pub id: String,
    pub url: String,
    pub tooltip: String,
}

/// An embedded diagram block (`mermaid id["Title"] { … }`), found but not parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct Embed {
    pub id: String,
    pub title: Option<String>,
    pub body: String,
    pub folded: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Document {
    /// the last top-level `direction`, `TB` by default
    pub direction: &'static str,
    pub states: Vec<State>,
    pub regions: Vec<Region>,
    pub transitions: Vec<Transition>,
    pub notes: Vec<Note>,
    pub classes: Vec<Class>,
    pub links: Vec<Link>,
    /// the front matter's `title`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(rename = "accTitle")]
    pub acc_title: String,
    #[serde(rename = "accDescr")]
    pub acc_descr: String,
    /// embedded diagram blocks (not part of the JSON model)
    #[serde(skip)]
    pub embeds: Vec<Embed>,
}

// the statements the parser reads

pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Ty {
    Default,
    Fork,
    Join,
    Choice,
    Divider,
    /// what a note statement carries
    Undefined,
}

#[derive(Clone, Debug)]
pub(crate) enum Desc {
    S(String),
    A(Vec<String>),
}

impl Desc {
    fn flat(&self) -> Vec<String> {
        match self {
            Desc::S(s) => vec![s.clone()],
            Desc::A(v) => v.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct StateItem {
    pub id: String,
    pub ty: Ty,
    /// None for what JavaScript reads as no description (undefined or `''`)
    pub desc: Option<Desc>,
    pub markdown: bool,
    pub doc: Option<Vec<Item>>,
    pub note: Option<(String, String)>,
    pub classes: Vec<String>,
    /// set by the translation: a `[*]` read as a start (true) or an end (false)
    pub start: Option<bool>,
    /// a `--`: the ordinal of the region it closes within its composite
    pub region: Option<usize>,
    /// a composite split by `--`: its last region's ordinal
    pub tail_region: Option<usize>,
    /// an embedded diagram block: index into the block records
    pub embed: Option<usize>,
}

impl StateItem {
    pub fn new(id: String, ty: Ty) -> StateItem {
        StateItem { id, ty, desc: None, markdown: false, doc: None, note: None, classes: Vec::new(), start: None, region: None, tail_region: None, embed: None }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Item {
    State(StateItem),
    Relation { s1: StateItem, s2: StateItem, desc: Option<String> },
    ClassDef { id: String, classes: String },
    Style { id: String, style_class: String },
    ApplyClass { id: String, style_class: String },
    Dir(&'static str),
    Click { id: String, url: String, tooltip: String },
    /// a statement whose action returned a string, which is ignored
    Noop,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BlockRec {
    pub title: Option<String>,
    pub folded: bool,
}

#[derive(Default)]
struct TableEntry {
    classes: Vec<String>,
    styles: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Rect,
    StateStart,
    StateEnd,
    Fork,
    Join,
    Choice,
    Divider,
    /// `rectWithTitle`
    WithDesc,
    /// `roundedWithTitle`
    Group,
}

struct GraphNode {
    id: String,
    shape: Option<Shape>,
    description: Desc,
    markdown: Vec<usize>,
    is_group: bool,
    region: bool,
    dir: Option<&'static str>,
    parent: Option<String>,
    classes: Vec<String>,
    styles: Vec<String>,
    embed: Option<usize>,
    content: bool,
    drawn: bool,
}

pub(crate) struct Builder {
    limits: Limits,
    table: FxMap<String, TableEntry>,
    class_index: FxMap<String, usize>,
    classes: Vec<Class>,
    links: Vec<Link>,
    nodes: Vec<GraphNode>,
    records: FxMap<String, usize>,
    regions: Vec<Region>,
    transitions: Vec<Transition>,
    notes: Vec<Note>,
    edge_count: usize,
    states: usize,
    pub acc_title: String,
    pub acc_descr: String,
    pub blocks: Vec<BlockRec>,
}

fn unquote(s: &str) -> &str {
    s.trim_matches('"')
}

fn region_id(composite: &str, k: usize) -> String {
    format!("{composite}:region{k}")
}

fn dir_of(doc: &[Item]) -> Option<&'static str> {
    let mut d = None;
    for it in doc {
        if let Item::Dir(v) = it {
            d = Some(*v);
        }
    }
    d
}

impl Builder {
    pub fn new(limits: Limits) -> Builder {
        Builder {
            limits,
            table: FxMap::default(),
            class_index: FxMap::default(),
            classes: Vec::new(),
            links: Vec::new(),
            nodes: Vec::new(),
            records: FxMap::default(),
            regions: Vec::new(),
            transitions: Vec::new(),
            notes: Vec::new(),
            edge_count: 0,
            states: 0,
            acc_title: String::new(),
            acc_descr: String::new(),
            blocks: Vec::new(),
        }
    }

    pub fn build(mut self, root: Vec<Item>, title: Option<String>) -> R<Document> {
        let mut top = StateItem::new("root".into(), Ty::Default);
        top.doc = Some(root);
        self.translate("root", &mut top, true);
        let doc = top.doc.take().unwrap_or_default();
        self.extract(&doc);
        top.doc = Some(doc);
        self.fetch(&top, None)?;
        let mut states = Vec::with_capacity(self.nodes.len());
        for n in &self.nodes {
            if n.region || !n.drawn {
                continue;
            }
            let lines: Vec<String> = match &n.description {
                Desc::S(s) => vec![s.clone()],
                Desc::A(v) => v.clone(),
            };
            if n.is_group && lines.len() > 1 {
                return Err(format!("A composite state takes one description, and `{}` has {}: remove the extra ones.", n.id, lines.len()));
            }
            let mut kind = if n.is_group {
                "composite"
            } else {
                match n.shape {
                    Some(Shape::StateStart) => "start",
                    Some(Shape::StateEnd) => "end",
                    Some(Shape::Fork) => "fork",
                    Some(Shape::Join) => "join",
                    Some(Shape::Choice) => "choice",
                    _ => "plain",
                }
            };
            let mut title = None;
            let mut folded = false;
            if let Some(e) = n.embed {
                kind = "embed";
                title = self.blocks[e].title.clone();
                folded = self.blocks[e].folded;
            }
            let descriptions = if lines.len() == 1 && lines[0] == n.id { Vec::new() } else { lines };
            states.push(State {
                id: n.id.clone(),
                kind,
                descriptions,
                markdown: if n.markdown.is_empty() { None } else { Some(n.markdown.clone()) },
                parent: n.parent.clone(),
                classes: n.classes.clone(),
                styles: n.styles.clone(),
                dir: if n.is_group { n.dir } else { None },
                title,
                folded,
            });
        }
        let direction = dir_of(top.doc.as_deref().unwrap_or(&[])).unwrap_or("TB");
        Ok(Document {
            direction,
            states,
            regions: self.regions,
            transitions: self.transitions,
            notes: self.notes,
            classes: self.classes,
            links: self.links,
            title,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            embeds: Vec::new(),
        })
    }

    fn translate(&mut self, scope: &str, item: &mut StateItem, first: bool) {
        if item.id == "[*]" {
            item.id = format!("{scope}{}", if first { "_start" } else { "_end" });
            item.start = Some(first);
        } else {
            let t = js_trim(&item.id);
            if t.len() != item.id.len() {
                item.id = t.to_string();
            }
        }
        let Some(doc) = item.doc.take() else { return };
        let has_divider = doc.iter().any(|s| matches!(s, Item::State(s) if s.ty == Ty::Divider));
        let mut doc = if has_divider {
            let mut regions: Vec<Item> = Vec::new();
            let mut current: Vec<Item> = Vec::new();
            for stmt in doc {
                match stmt {
                    Item::State(mut s) if s.ty == Ty::Divider => {
                        s.doc = Some(std::mem::take(&mut current));
                        regions.push(Item::State(s));
                    }
                    other => current.push(other),
                }
            }
            if !current.is_empty() {
                let Some(Item::State(last)) = regions.last_mut() else { unreachable!() };
                let kept = last.doc.take();
                let mut tail = last.clone();
                last.doc = kept;
                tail.doc = Some(current);
                tail.region = Some(item.tail_region.unwrap_or(regions.len() + 1));
                regions.push(Item::State(tail));
                for (k, r) in regions.iter_mut().enumerate() {
                    if let Item::State(r) = r {
                        r.id = region_id(&item.id, r.region.unwrap_or(k + 1));
                    }
                }
                regions
            } else {
                // the last region is empty: nothing is split, and the `--` are dropped
                regions
                    .into_iter()
                    .flat_map(|r| match r {
                        Item::State(mut s) => s.doc.take().unwrap_or_default(),
                        _ => Vec::new(),
                    })
                    .collect()
            }
        } else {
            doc
        };
        let id = item.id.clone();
        for stmt in doc.iter_mut() {
            match stmt {
                Item::Relation { s1, s2, .. } => {
                    self.translate(&id, s1, true);
                    self.translate(&id, s2, false);
                }
                Item::State(s) => self.translate(&id, s, true),
                _ => {}
            }
        }
        item.doc = Some(doc);
    }

    fn add_state(&mut self, id: &str, classes: &[String]) -> &mut TableEntry {
        let key = js_trim(id).to_string();
        self.table.entry(key.clone()).or_default();
        for c in classes {
            self.set_css_class(&key, js_trim(c));
        }
        self.table.get_mut(&key).unwrap()
    }

    fn set_css_class(&mut self, ids: &str, cls: &str) {
        for id in ids.split(',') {
            if !self.table.contains_key(id) {
                self.add_state(id, &[]);
                let e = self.table.get_mut(js_trim(id)).unwrap();
                e.classes.push(cls.to_string());
            } else {
                self.table.get_mut(id).unwrap().classes.push(cls.to_string());
            }
        }
    }

    fn extract(&mut self, root: &[Item]) {
        for item in root {
            match item {
                Item::State(s) => {
                    self.add_state(&s.id, &[]);
                }
                Item::Relation { s1, s2, .. } => {
                    self.add_state(&s1.id, &s1.classes);
                    self.add_state(&s2.id, &s2.classes);
                }
                Item::ClassDef { id, classes } => self.add_style_class(js_trim(id), classes),
                Item::Style { id, style_class } => {
                    let styles: Vec<String> = style_class.split(',').map(|x| js_trim(&x.replace(';', "")).to_string()).collect();
                    for id in js_trim(id).split(',') {
                        if !self.table.contains_key(id) {
                            self.add_state(id, &[]);
                            self.table.get_mut(js_trim(id)).unwrap().styles = styles.clone();
                        } else {
                            self.table.get_mut(id).unwrap().styles = styles.clone();
                        }
                    }
                }
                Item::ApplyClass { id, style_class } => self.set_css_class(js_trim(id), style_class),
                Item::Click { id, url, tooltip } => self.links.push(Link { id: id.clone(), url: unquote(url).to_string(), tooltip: unquote(tooltip).to_string() }),
                Item::Dir(_) | Item::Noop => {}
            }
        }
    }

    fn add_style_class(&mut self, id: &str, attributes: &str) {
        let idx = match self.class_index.get(id) {
            Some(&i) => i,
            None => {
                self.classes.push(Class { id: id.to_string(), styles: Vec::new(), text_styles: Vec::new() });
                self.class_index.insert(id.to_string(), self.classes.len() - 1);
                self.classes.len() - 1
            }
        };
        if attributes.is_empty() {
            return;
        }
        let c = &mut self.classes[idx];
        for attrib in attributes.split(',') {
            // `replace(/([^;]*);/, '$1')`: the first `;` goes
            let fixed = match attrib.find(';') {
                Some(p) => format!("{}{}", &attrib[..p], &attrib[p + 1..]),
                None => attrib.to_string(),
            };
            let fixed = js_trim(&fixed).to_string();
            if attrib.contains("color") {
                c.text_styles.push(fixed.replacen("fill", "bgFill", 1).replacen("color", "fill", 1));
            }
            c.styles.push(fixed);
        }
    }

    fn fetch(&mut self, item: &StateItem, parent: Option<&str>) -> R<()> {
        if item.id != "root" {
            self.node(item, parent.unwrap_or("root"))?;
        }
        let Some(doc) = &item.doc else { return Ok(()) };
        for stmt in doc {
            match stmt {
                Item::State(s) => self.fetch(s, Some(&item.id))?,
                Item::Relation { s1, s2, desc } => {
                    self.fetch(s1, Some(&item.id))?;
                    self.fetch(s2, Some(&item.id))?;
                    let n = self.edge_count;
                    self.edge_count += 1;
                    self.transitions.push(Transition { id: format!("edge{n}"), from: s1.id.clone(), to: s2.id.clone(), label: desc.clone().unwrap_or_default() });
                    if self.transitions.len() > self.limits.max_edges {
                        return Err(format!("The diagram has more than {} transitions, the limit.", self.limits.max_edges));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn node(&mut self, item: &StateItem, parent: &str) -> R<()> {
        let id = item.id.as_str();
        let mut drawn = false;
        let ri = match self.records.get(id) {
            Some(&i) => i,
            None => {
                let mut shape = Some(Shape::Rect);
                if item.start == Some(true) {
                    shape = Some(Shape::StateStart);
                } else if item.start == Some(false) {
                    shape = Some(Shape::StateEnd);
                }
                match item.ty {
                    Ty::Default => {}
                    Ty::Fork => shape = Some(Shape::Fork),
                    Ty::Join => shape = Some(Shape::Join),
                    Ty::Choice => shape = Some(Shape::Choice),
                    Ty::Divider => shape = Some(Shape::Divider),
                    Ty::Undefined => shape = None,
                }
                let entry = self.table.get(id);
                let is_drawn = !id.is_empty() && id != "</join></fork>" && id != "</choice>";
                self.nodes.push(GraphNode {
                    id: id.to_string(),
                    shape,
                    description: Desc::S(id.to_string()),
                    markdown: Vec::new(),
                    is_group: false,
                    region: false,
                    dir: None,
                    parent: None,
                    classes: entry.map(|e| e.classes.clone()).unwrap_or_default(),
                    styles: entry.map(|e| e.styles.clone()).unwrap_or_default(),
                    embed: None,
                    content: false,
                    drawn: is_drawn,
                });
                let i = self.nodes.len() - 1;
                self.records.insert(id.to_string(), i);
                drawn = is_drawn;
                i
            }
        };
        if item.embed.is_some() || self.nodes[ri].embed.is_some() {
            self.block_mention(ri, item)?;
        }
        Self::describe(&mut self.nodes[ri], item.desc.as_ref(), item.markdown);
        if !self.nodes[ri].is_group && item.doc.is_some() {
            self.group(ri, item, parent);
        }
        if drawn && !self.nodes[ri].region {
            self.states += 1;
            if self.states > self.limits.max_nodes {
                return Err(format!("The diagram has more than {} states, the limit.", self.limits.max_nodes));
            }
        }
        if item.doc.is_some() || item.desc.is_some() {
            self.nodes[ri].content = true;
        }
        if parent != "root" && !self.holds(id, parent) {
            self.nodes[ri].parent = Some(parent.to_string());
        }
        if let Some((position, text)) = &item.note {
            let side = if position == "left of" { "left" } else { "right" };
            self.notes.push(Note { target: id.to_string(), side, text: text.clone() });
            self.edge_count += 1;
        }
        Ok(())
    }

    /// whether the scope `scope` is the state `id` or sits inside it, by the parents filed so far
    fn holds(&self, id: &str, scope: &str) -> bool {
        let mut at = Some(scope);
        while let Some(a) = at {
            if a == id {
                return true;
            }
            at = self.records.get(a).and_then(|&i| self.nodes[i].parent.as_deref());
        }
        false
    }

    fn block_mention(&mut self, ri: usize, item: &StateItem) -> R<()> {
        let id = self.nodes[ri].id.clone();
        if item.embed.is_some() && self.nodes[ri].embed.is_none() {
            if self.nodes[ri].content {
                return Err(format!("Duplicate id `{id}`: it names the `mermaid {id}` block, so it cannot also be a composite state or a state with a description."));
            }
            self.nodes[ri].embed = item.embed;
            return Ok(());
        }
        if item.embed.is_some() {
            return Err(format!("Duplicate block id `{id}`: another `mermaid {id}` block has it."));
        }
        if item.doc.is_some() || item.desc.is_some() {
            return Err(format!("Duplicate id `{id}`: it names the `mermaid {id}` block, so it cannot also be a composite state or a state with a description."));
        }
        Ok(())
    }

    fn describe(rec: &mut GraphNode, d: Option<&Desc>, markdown: bool) {
        if let Some(d) = d {
            if markdown {
                let at = match &rec.description {
                    Desc::A(v) => v.len(),
                    Desc::S(s) => {
                        if !s.is_empty() && *s != rec.id { 1 } else { 0 }
                    }
                };
                rec.markdown.push(at);
            }
            let old = std::mem::replace(&mut rec.description, Desc::S(String::new()));
            match old {
                Desc::A(mut v) => {
                    rec.shape = Some(Shape::WithDesc);
                    v.extend(d.flat());
                    rec.description = Desc::A(v);
                }
                Desc::S(s) if !s.is_empty() => {
                    rec.shape = Some(Shape::WithDesc);
                    let mut v = Vec::new();
                    if s != rec.id {
                        v.push(s);
                    }
                    v.extend(d.flat());
                    rec.description = Desc::A(v);
                }
                Desc::S(_) => {
                    rec.shape = Some(Shape::Rect);
                    rec.description = d.clone();
                }
            }
        }
        if let Desc::A(v) = &rec.description {
            if v.len() == 1 && rec.shape == Some(Shape::WithDesc) {
                rec.shape = Some(if rec.is_group { Shape::Group } else { Shape::Rect });
            }
        }
    }

    /// the first mention with statements makes the node a composite (or a region)
    fn group(&mut self, ri: usize, item: &StateItem, parent: &str) {
        let dir = item.doc.as_deref().and_then(dir_of);
        let rec = &mut self.nodes[ri];
        rec.is_group = true;
        if dir.is_some() {
            rec.dir = dir;
        }
        if item.ty == Ty::Divider {
            rec.shape = Some(Shape::Divider);
            rec.region = true;
            self.regions.push(Region { id: item.id.clone(), parent: parent.to_string(), dir });
        } else {
            rec.shape = Some(Shape::Group);
        }
    }
}
