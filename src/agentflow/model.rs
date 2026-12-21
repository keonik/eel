//! The model an agentflow parse builds: the plain data of Mermaid 13's `AgentflowModel` (what its
//! `prepare()` returns for an `agentflow`), and the builder the parser drives, which does what
//! v12's `AgentFlowDB` did with each parsed statement, in the same order, on the flow family's
//! builder (links, `linkStyle`, `classDef`, `class`, `click` and the accessibility fields).

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasherDefault;

use serde::Serialize;
use serde_json::Value;

use crate::shared::yaml::{self, YamlMap, is_js_space, js_string, js_truthy};
use crate::flowchart::shape_names;

/// How a label is to be read: `text` (plain), `string` (it was written in quotes) or `markdown`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LabelType {
    Text,
    String,
    Markdown,
}

/// The pinned top-left corner of a node (`A@{ x: 40, y: 120 }`), in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct Pin {
    pub x: i64,
    pub y: i64,
}

/// What a vertex is for (Mermaid's `VertexKind`): drawn from its shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Tool,
    Input,
    Decision,
    Refdoc,
    Action,
    Connector,
}

/// The shape an agentflow vertex is drawn with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Shape {
    #[serde(rename = "rounded")]
    Rounded,
    #[serde(rename = "fr-rect")]
    FrRect,
    #[serde(rename = "lean-r")]
    LeanR,
    #[serde(rename = "diam")]
    Diam,
    #[serde(rename = "lin-doc")]
    LinDoc,
    #[serde(rename = "hex")]
    Hex,
}

/// A node or connector.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vertex {
    pub id: String,
    pub text: String,
    pub label_type: LabelType,
    /// Mermaid's type: a bracket shape (`square`, `round`, `diamond`, …) or a `@{ shape }` name
    /// after alias resolution (`task` is `roundedRect`); none for a bare id
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    pub kind: Kind,
    /// the shape it is drawn with (a removed or unsupported one is drawn `rounded`)
    pub shape: Shape,
    /// declared with `connector`
    pub connector: bool,
    pub styles: Vec<String>,
    pub classes: Vec<String>,
    /// `[|field:value|…]` properties
    pub props: BTreeMap<String, String>,
    /// every `@{ … }` key as written (merged over the mentions; `shape` resolved)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<YamlMap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
    /// the flow that holds it (after the containment cut)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// the outermost collapsed flow it is hidden in
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsed_into: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
}

/// An edge's meaning: `-->` sequence, `--x` failure, `-.-` reference.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Semantic {
    Sequence,
    Failure,
    Reference,
}

/// A link between two nodes (one `A --> B & C` makes one per start and end).
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// `L_<start>_<end>_<n>`, or the author's `e1@` id
    pub id: String,
    pub is_user_defined_id: bool,
    pub start: String,
    pub end: String,
    /// `arrow_point`, `arrow_cross`, `arrow_open` (or `INVALID`)
    #[serde(rename = "type")]
    pub r#type: &'static str,
    /// `normal` or `dotted` (or `INVALID`)
    pub stroke: &'static str,
    pub text: String,
    pub label_type: LabelType,
    pub classes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub semantic: Option<Semantic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<YamlMap>,
}

/// `classDef name fill:#f9f,color:#000`
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Class {
    pub id: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}

/// A `flow … end` container.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flow {
    pub id: String,
    pub title: String,
    pub label_type: LabelType,
    /// member ids in the order Mermaid lists them (vertices, connectors and flows)
    pub nodes: Vec<String>,
    pub classes: Vec<String>,
    pub styles: Vec<String>,
    /// `direction …` in the flow, as written (`TD` too)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<YamlMap>,
    /// `view: collapsed` in its metadata
    pub collapsed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsed_into: Option<String>,
}

/// `click A "https://…" "tooltip" _blank`
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Link {
    pub id: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// `click A callback` or `click A call fn(args)` (recorded, never run)
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Callback {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
}

/// One of the diagnostics Mermaid's `getData` reports: a shape drawn as the default, or a
/// containment that would close a cycle.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: &'static str,
    pub severity: &'static str,
    pub message: String,
    pub node_id: String,
}

/// A parsed agentflow: what Mermaid 13's parser builds, field for field (serialized as JSON it is
/// the same object Mermaid's `prepare()` returns, minus AST ids, warnings and source ranges).
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    /// `TB`, `BT`, `LR` or `RL`, or the header's `BR`, which Mermaid keeps
    pub direction: String,
    /// vertices and connectors in Mermaid's order (a connector keeps a replaced vertex's place)
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
    /// flows in Mermaid's order: each when its `end` closes it, so inner flows first
    pub flows: Vec<Flow>,
    /// connector ids in declaration order
    pub connectors: Vec<String>,
    /// ids written in a `global … end` block
    pub globals: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_interpolate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_style: Option<Vec<String>>,
    pub classes: Vec<Class>,
    /// `[id, tooltip]` in the order the ids first got one
    pub tooltips: Vec<(String, String)>,
    pub links: Vec<Link>,
    pub callbacks: Vec<Callback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub findings: Vec<Finding>,
}

/// v0.8.1's aliases; `lean_right` is the fix after mermaid 12.2.0
fn alias(shape: &str) -> &str {
    match shape {
        "task" => "roundedRect",
        "tool" => "subroutine",
        "input" => "lean-right",
        "lean_right" => "lean-right",
        "decision" => "diamond",
        "refdoc" => "lin-doc",
        "action" => "hexagon",
        "round" => "rect",
        other => other,
    }
}

/// shapes v0.8.1 removed: drawn as the default, with `SHAPE_REMOVED`
const REMOVED: &[&str] = &[
    "doc", "stadium", "terminal", "circle", "trapezoid", "inv_trapezoid", "inv-trapezoid", "doublecircle", "double-circle", "typeDeclaration", "procs", "lean_left", "lean-left", "in-out", "cylinder", "ellipse", "odd", "tag-rect", "tagged-rectangle", "delay", "half-rounded-rectangle", "lin-rect", "lined-rectangle", "win-pane", "window-pane", "curv-trap", "curved-trapezoid",
];

/// the shape each allowed resolved name is drawn with
fn allowed(name: &str) -> Option<Shape> {
    Some(match name {
        "roundedRect" => Shape::Rounded,
        "subroutine" | "subprocess" | "subproc" | "framed-rectangle" => Shape::FrRect,
        "lean-right" => Shape::LeanR,
        "diamond" => Shape::Diam,
        "lin-doc" | "lined-document" => Shape::LinDoc,
        "hexagon" | "hex" => Shape::Hex,
        _ => return None,
    })
}

fn kind_of(shape: Shape) -> Kind {
    match shape {
        Shape::Rounded => Kind::Task,
        Shape::FrRect => Kind::Tool,
        Shape::LeanR => Kind::Input,
        Shape::Diam => Kind::Decision,
        Shape::LinDoc => Kind::Refdoc,
        Shape::Hex => Kind::Action,
    }
}

/// v12 `deriveVertexKind`
fn vertex_kind(ty: Option<&str>) -> Kind {
    kind_of(ty.and_then(|t| allowed(alias(t))).unwrap_or(Shape::Rounded))
}

/// v12 `getTypeFromVertex`, then `normaliseNodeShapes`: the shape drawn, its name and the problem
fn drawn_shape(ty: Option<&str>) -> (Shape, String, Option<&'static str>) {
    let resolved = ty.map(alias);
    let name = match resolved {
        None | Some("square") => "squareRect",
        Some(n) => n,
    };
    if name == "squareRect" || name == "rect" {
        return (Shape::Rounded, name.to_string(), None);
    }
    if REMOVED.contains(&name) {
        return (Shape::Rounded, name.to_string(), Some("removed"));
    }
    match allowed(name) {
        Some(s) => (s, name.to_string(), None),
        None => (Shape::Rounded, name.to_string(), Some("unsupported")),
    }
}

fn is_valid_shape(name: &str) -> bool {
    shape_names().any(|n| n == name)
}

/// the id Mermaid reserves for its connectors pseudo-flow
pub(crate) const RESERVED_ID: &str = "connectors";

/// Resource limits, with Mermaid 13's defaults: a breach rejects the diagram.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// characters (UTF-16 units) of text, front matter and directives included
    pub max_source_length: usize,
    /// edges a diagram may make (`A & B --> C & D` makes four)
    pub max_edges: usize,
    /// nodes a diagram may make
    pub max_nodes: usize,
    /// how deep flows may nest
    pub max_depth: usize,
}

impl Limits {
    /// Mermaid 13's defaults: 50,000 characters, 5,000 edges, 10,000 nodes, 100 levels.
    pub const MERMAID: Limits = Limits { max_source_length: 50_000, max_edges: 5_000, max_nodes: 10_000, max_depth: 100 };
    /// No limits.
    pub const NONE: Limits = Limits { max_source_length: usize::MAX, max_edges: usize::MAX, max_nodes: usize::MAX, max_depth: usize::MAX };
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::MERMAID
    }
}

type R<T> = Result<T, String>;
type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

#[derive(Default, Clone, Copy)]
pub(crate) struct FxHasher(u64);

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.0;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            h = (h.rotate_left(5) ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(K);
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rest.len()].copy_from_slice(rest);
            h = (h.rotate_left(5) ^ u64::from_le_bytes(buf) ^ ((rest.len() as u64) << 56)).wrapping_mul(K);
        }
        self.0 = h;
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.0 = (self.0.rotate_left(5) ^ i as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A node mention: its name.
pub(crate) struct Mention<'a> {
    pub name: Cow<'a, str>,
}

/// A label as the parser read it.
pub(crate) struct Label<'a> {
    pub text: Cow<'a, str>,
    pub ty: LabelType,
}

/// What one mention of a vertex sets.
#[derive(Default)]
pub(crate) struct Parts<'a> {
    pub label: Option<Label<'a>>,
    pub typ: Option<&'static str>,
    pub styles: Option<Vec<String>>,
    pub props: Option<(String, String)>,
    /// `@{ … }`: Some(map) for a block (an empty one for a block that is no map)
    pub data: Option<YamlMap>,
}

/// An item of a block body as Mermaid's grammar collects it.
pub(crate) enum DocItem {
    One(String),
    Many(Vec<String>),
    Dir(&'static str),
}

pub(crate) struct LinkInfo {
    pub r#type: &'static str,
    pub stroke: &'static str,
    pub length: Option<u32>,
    pub semantic: Option<Semantic>,
    pub text: Option<(String, LabelType)>,
    pub id: Option<String>,
}

pub(crate) struct Builder {
    pub direction: String,
    vertices: Vec<Vertex>,
    vidx: FxMap<String, usize>,
    edges: Vec<Edge>,
    edge_by_id: FxMap<String, usize>,
    indexed: usize,
    user_ids: bool,
    pair_count: FxMap<(String, String), u32>,
    classes: Vec<Class>,
    class_index: FxMap<String, usize>,
    tooltips: Vec<(String, String)>,
    tip_index: FxMap<String, usize>,
    links: Vec<Link>,
    callbacks: Vec<Callback>,
    default_interpolate: Option<String>,
    default_style: Option<Vec<String>>,
    pub acc_title: String,
    pub acc_descr: String,
    flows: Vec<Flow>,
    flow_idx: FxMap<String, usize>,
    connector_ids: Vec<String>,
    global_nodes: Vec<String>,
    global_set: HashSet<String>,
    members: HashSet<String>,
    sub_count: usize,
    findings: Vec<Finding>,
    limits: Limits,
    inherit_dir: bool,
}

/// `flowLabelType`: anything but `text` and `string` is markdown
pub(crate) fn label_type_of(v: &Value) -> LabelType {
    match v {
        Value::String(s) if s == "string" => LabelType::String,
        Value::String(s) if s == "text" => LabelType::Text,
        _ => LabelType::Markdown,
    }
}

/// `text` without the quotes around it, if it has both
fn unquote(text: &str) -> &str {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') { &text[1..text.len() - 1] } else { text }
}

/// JavaScript `trim()`
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `/^`([^`]*)`$/` on a trimmed label: the text inside the backticks
fn text_md(t: &str) -> Option<&str> {
    let inner = t.strip_prefix('`')?.strip_suffix('`')?;
    if inner.contains('`') { None } else { Some(inner) }
}

/// a YAML value as JavaScript's `toString` writes it (v12's sanitiser)
fn v12_text(v: &Value) -> String {
    match v {
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { v12_text(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        Value::String(s) if yaml::nonfinite(v).is_none() => s.clone(),
        Value::String(_) => "null".into(),
        other => other.to_string(),
    }
}

impl Builder {
    pub fn new(limits: Limits, inherit_dir: bool) -> Builder {
        Builder {
            direction: "TB".into(),
            vertices: Vec::new(),
            vidx: FxMap::default(),
            edges: Vec::new(),
            edge_by_id: FxMap::default(),
            indexed: 0,
            user_ids: false,
            pair_count: FxMap::default(),
            classes: Vec::new(),
            class_index: FxMap::default(),
            tooltips: Vec::new(),
            tip_index: FxMap::default(),
            links: Vec::new(),
            callbacks: Vec::new(),
            default_interpolate: None,
            default_style: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            flows: Vec::new(),
            flow_idx: FxMap::default(),
            connector_ids: Vec::new(),
            global_nodes: Vec::new(),
            global_set: HashSet::new(),
            members: HashSet::new(),
            sub_count: 0,
            findings: Vec::new(),
            limits,
            inherit_dir,
        }
    }

    pub fn reserve(&mut self, tokens: usize) {
        self.vertices.reserve(tokens / 8);
        self.edges.reserve(tokens / 10);
    }

    fn new_vertex(id: &str) -> Vertex {
        Vertex {
            id: id.to_string(),
            text: id.to_string(),
            label_type: LabelType::Text,
            r#type: None,
            kind: Kind::Task,
            shape: Shape::Rounded,
            connector: false,
            styles: Vec::new(),
            classes: Vec::new(),
            props: BTreeMap::new(),
            metadata: None,
            pin: None,
            parent: None,
            collapsed_into: None,
            link: None,
            link_target: None,
        }
    }

    /// v12 `addVertex`: route `parts` to a flow, connector or edge, else to the vertex `id`
    pub fn add_vertex(&mut self, id: &str, parts: Parts) -> R<()> {
        if trim(id).is_empty() {
            return Ok(());
        }
        // v12 resolved the alias in the metadata itself before routing it anywhere
        let mut doc = parts.data;
        let mut authored: Option<Value> = None;
        if let Some(d) = doc.as_mut() {
            authored = d.get("shape").cloned();
            if let Some(Value::String(s)) = &authored {
                if yaml::nonfinite(&Value::String(s.clone())).is_none() {
                    let resolved = alias(s);
                    if resolved != s {
                        d.insert("shape".into(), Value::String(resolved.to_string()));
                    }
                }
            }
        }
        // routed: a flow's or a connector's metadata, the reserved id, an edge id
        if let Some(&fi) = self.flow_idx.get(id) {
            if let Some(d) = &doc {
                let flow = &mut self.flows[fi];
                let m = flow.metadata.get_or_insert_with(YamlMap::new);
                for (k, v) in d {
                    m.insert(k.clone(), yaml::sanitize(v.clone()));
                }
                flow.collapsed = m.get("view").is_some_and(|v| v == "collapsed");
                return Ok(());
            }
        }
        if let (Some(&vi), Some(d)) = (self.vidx.get(id), &doc) {
            if self.vertices[vi].connector {
                let m = self.vertices[vi].metadata.get_or_insert_with(YamlMap::new);
                for (k, v) in d {
                    m.insert(k.clone(), yaml::sanitize(v.clone()));
                }
                return Ok(());
            }
        }
        if id == RESERVED_ID {
            return Ok(());
        }
        if let Some(ei) = self.edge_named(id) {
            if let Some(d) = &doc {
                self.edge_data(ei, d);
            }
            return Ok(());
        }
        let vi = match self.vidx.get(id) {
            Some(&vi) => vi,
            None => {
                if self.vertices.len() >= self.limits.max_nodes {
                    return Err(format!("Node limit exceeded: the diagram has more than {} nodes.", self.limits.max_nodes));
                }
                let vi = self.vertices.len();
                self.vertices.push(Self::new_vertex(id));
                self.vidx.insert(id.to_string(), vi);
                vi
            }
        };
        let v = &mut self.vertices[vi];
        if let Some(label) = parts.label {
            v.label_type = label.ty;
            v.text = unquote(trim(&label.text)).to_string();
        }
        if let Some(t) = parts.typ {
            v.r#type = Some(t.to_string());
        }
        if let Some(styles) = parts.styles {
            v.styles.extend(styles);
        }
        if let Some((k, val)) = parts.props {
            v.props.insert(k, val);
        }
        let Some(doc) = doc else { return Ok(()) };
        let m = v.metadata.get_or_insert_with(YamlMap::new);
        for (k, val) in &doc {
            m.insert(k.clone(), yaml::sanitize(val.clone()));
        }
        // the metadata `shape`
        if let Some(shape) = doc.get("shape").filter(|s| js_truthy(s)) {
            let authored = authored.unwrap_or(Value::Null);
            let Value::String(a) = &authored else {
                return Err(format!("No such shape: {}.", js_string(&authored)));
            };
            if yaml::nonfinite(&authored).is_some() {
                return Err(format!("No such shape: {}.", js_string(&authored)));
            }
            if *a != a.to_lowercase() || a.contains('_') {
                return Err(format!("No such shape: {a}. Shape names should be lowercase."));
            }
            let resolved = js_string(shape);
            if !is_valid_shape(&resolved) {
                return Err(format!("No such shape: {resolved}."));
            }
            v.r#type = Some(resolved);
        }
        // `label` and `labelType`, as v12 read them
        if doc.get("label").is_some_and(js_truthy) {
            let label = doc.get("label").unwrap();
            let ty = doc.get("labelType");
            let text = v12_text(label);
            let md = if ty.is_none() { text_md(trim(&text)) } else { None };
            match md {
                Some(md) => {
                    v.text = md.to_string();
                    v.label_type = LabelType::Markdown;
                }
                None => {
                    v.text = text;
                    v.label_type = match ty {
                        None => LabelType::Text,
                        Some(t) => label_type_of(t),
                    };
                }
            }
        }
        // the pin: both `x` and `y` integers within 1e9, else nothing (Mermaid warns)
        let integer = |x: Option<&Value>| x.and_then(|x| x.as_f64()).filter(|f| f.fract() == 0.0 && f.abs() <= 1e9).map(|f| f as i64);
        if let (Some(x), Some(y)) = (integer(doc.get("x")), integer(doc.get("y"))) {
            v.pin = Some(Pin { x, y });
        }
        Ok(())
    }

    /// the index of the edge `id` names (the first one given it), if any
    fn edge_named(&mut self, id: &str) -> Option<usize> {
        if !self.user_ids && !id.starts_with("L_") {
            return None;
        }
        while self.indexed < self.edges.len() {
            let e = &self.edges[self.indexed];
            if !self.edge_by_id.contains_key(&e.id) {
                self.edge_by_id.insert(e.id.clone(), self.indexed);
            }
            self.indexed += 1;
        }
        self.edge_by_id.get(id).copied()
    }

    /// an edge's `@{…}` keys: all kept as metadata, the presentation ones typed
    fn edge_data(&mut self, ei: usize, doc: &YamlMap) {
        let edge = &mut self.edges[ei];
        let m = edge.metadata.get_or_insert_with(YamlMap::new);
        for (k, v) in doc {
            m.insert(k.clone(), yaml::sanitize(v.clone()));
        }
        match doc.get("animate") {
            Some(Value::Bool(b)) => edge.animate = Some(*b),
            Some(Value::String(s)) if s == "true" => edge.animate = Some(true),
            Some(Value::String(s)) if s == "false" => edge.animate = Some(false),
            _ => {}
        }
        if let Some(Value::String(a)) = doc.get("animation") {
            if a == "fast" || a == "slow" {
                edge.animation = Some(a.clone());
            }
        }
        if let Some(Value::String(c)) = doc.get("curve") {
            edge.interpolate = Some(c.clone());
        }
    }

    /// v12 `addLink`: every start to every end; the user id goes to the last-start/first-end pair
    pub fn add_link(&mut self, starts: &[Mention], ends: &[Mention], info: &LinkInfo) -> R<()> {
        let wanted = self.edges.len().saturating_add(starts.len().saturating_mul(ends.len()));
        if wanted > self.limits.max_edges {
            return Err(format!("Edge limit exceeded: the diagram asks for {wanted} edges, but the limit is {}.", self.limits.max_edges));
        }
        let id = info.id.as_ref().map(|i| i.replacen('@', "", 1)).filter(|i| !i.is_empty());
        self.edges.reserve(starts.len() * ends.len());
        let text = info.text.as_ref().map(|(t, ty)| (unquote(trim(t)).to_string(), *ty));
        let last_start = &starts[starts.len() - 1].name;
        let first_end = &ends[0].name;
        for start in starts {
            for end in ends {
                let own = if start.name == *last_start && end.name == *first_end { id.as_deref() } else { None };
                let mut edge = Edge {
                    id: String::new(),
                    is_user_defined_id: false,
                    start: start.name.to_string(),
                    end: end.name.to_string(),
                    r#type: info.r#type,
                    stroke: info.stroke,
                    text: String::new(),
                    label_type: LabelType::Text,
                    classes: Vec::new(),
                    length: info.length.map(|l| l.min(10)),
                    semantic: info.semantic,
                    style: None,
                    interpolate: self.default_interpolate.clone(),
                    animate: None,
                    animation: None,
                    metadata: None,
                };
                if let Some((t, ty)) = &text {
                    edge.text = t.clone();
                    edge.label_type = *ty;
                }
                let pair = (start.name.to_string(), end.name.to_string());
                let count = self.pair_count.get(&pair).copied().unwrap_or(0);
                match own.filter(|i| self.edge_named(i).is_none()) {
                    Some(i) => {
                        edge.id = i.to_string();
                        edge.is_user_defined_id = true;
                        self.user_ids = true;
                    }
                    None => {
                        edge.id = format!("L_{}_{}_{}", start.name, end.name, if count == 0 { 0 } else { count + 1 });
                    }
                }
                self.edges.push(edge);
                self.pair_count.insert(pair, count + 1);
            }
        }
        Ok(())
    }

    fn edge_at(&self, pos: &str) -> R<usize> {
        let canonical = pos == "0" || (!pos.is_empty() && !pos.starts_with('0') && pos.bytes().all(|b| b.is_ascii_digit()));
        match pos.parse::<usize>() {
            Ok(i) if canonical && i < self.edges.len() => Ok(i),
            _ => Err(format!("The index {pos} for linkStyle is out of bounds.")),
        }
    }

    pub fn update_link_interpolate(&mut self, positions: &[String], interpolate: &str) -> R<()> {
        for pos in positions {
            if pos == "default" {
                self.default_interpolate = Some(interpolate.to_string());
            } else {
                let i = self.edge_at(pos)?;
                self.edges[i].interpolate = Some(interpolate.to_string());
            }
        }
        Ok(())
    }

    pub fn update_link(&mut self, positions: &[String], mut style: Vec<String>) -> R<()> {
        // Mermaid shares one array between all the positions (and the default), and adds
        // `fill:none` to it once
        let mut targets = Vec::new();
        let mut to_default = false;
        for pos in positions {
            if pos == "default" {
                to_default = true;
                continue;
            }
            let i = self.edge_at(pos)?;
            if !style.is_empty() && !style.iter().any(|s| s.starts_with("fill")) {
                style.push("fill:none".into());
            }
            targets.push(i);
        }
        if to_default {
            self.default_style = Some(style.clone());
        }
        for i in targets {
            self.edges[i].style = Some(style.clone());
        }
        Ok(())
    }

    pub fn add_class(&mut self, ids: &str, styles: &[String]) {
        let joined = styles.join(",");
        let style: Vec<String> = if joined.contains("\\,") || joined.contains("§§§") {
            joined.replace("\\,", "§§§").replace(',', ";").replace("§§§", ",").split(';').map(String::from).collect()
        } else {
            joined.split([',', ';']).map(String::from).collect()
        };
        for id in ids.split(',') {
            let ci = match self.class_index.get(id) {
                Some(&c) => c,
                None => {
                    self.classes.push(Class { id: id.to_string(), styles: Vec::new(), text_styles: Vec::new() });
                    self.class_index.insert(id.to_string(), self.classes.len() - 1);
                    self.classes.len() - 1
                }
            };
            let def = &mut self.classes[ci];
            for s in &style {
                if s.contains("color") {
                    def.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                def.styles.push(s.clone());
            }
        }
    }

    pub fn set_direction(&mut self, dir: &str) {
        let mut d = trim(dir).to_string();
        if d.contains('<') {
            d = "RL".into();
        }
        if d.contains('^') {
            d = "BT".into();
        }
        if d.contains('>') {
            d = "LR".into();
        }
        if d.contains('v') {
            d = "TB".into();
        }
        if d == "TD" {
            d = "TB".into();
        }
        self.direction = d;
    }

    pub fn set_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            if let Some(&vi) = self.vidx.get(id) {
                self.vertices[vi].classes.push(class.to_string());
            }
            if let Some(ei) = self.edge_named(id) {
                self.edges[ei].classes.push(class.to_string());
            }
            if let Some(&fi) = self.flow_idx.get(id) {
                self.flows[fi].classes.push(class.to_string());
            }
        }
    }

    pub fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for id in ids.split(',') {
            match self.tip_index.get(id) {
                Some(&i) => self.tooltips[i].1 = tooltip.to_string(),
                None => {
                    self.tip_index.insert(id.to_string(), self.tooltips.len());
                    self.tooltips.push((id.to_string(), tooltip.to_string()));
                }
            }
        }
    }

    pub fn set_link(&mut self, ids: &str, url: &str, target: Option<&str>) {
        let trimmed = trim(url);
        for id in ids.split(',') {
            self.links.push(Link { id: id.to_string(), url: trimmed.to_string(), target: target.map(String::from) });
            if let Some(&vi) = self.vidx.get(id) {
                let v = &mut self.vertices[vi];
                v.link = Some(trimmed.to_string());
                v.link_target = target.map(String::from);
            }
        }
        self.set_class(ids, "clickable");
    }

    pub fn set_click_event(&mut self, ids: &str, name: &str, args: Option<&str>) {
        for id in ids.split(',') {
            self.callbacks.push(Callback { id: id.to_string(), name: name.to_string(), args: args.map(String::from) });
        }
        self.set_class(ids, "clickable");
    }

    pub fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text.trim_start_matches(is_js_space).to_string();
    }

    pub fn set_acc_description(&mut self, text: &str) {
        // /\n\s+/g -> \n
        let mut out = String::with_capacity(text.len());
        let mut it = text.chars().peekable();
        while let Some(c) = it.next() {
            out.push(c);
            if c == '\n' {
                while it.peek().is_some_and(|n| is_js_space(*n)) {
                    it.next();
                }
            }
        }
        self.acc_descr = out;
    }

    /// what a block's body lists: its ids (each once, no blank one) and its direction
    fn listed(&self, list: &[DocItem]) -> (Vec<String>, Option<String>) {
        fn add<'l>(item: &'l str, seen: &mut HashSet<&'l str>, nodes: &mut Vec<String>) {
            if !trim(item).is_empty() && seen.insert(item) {
                nodes.push(item.to_string());
            }
        }
        let mut seen: HashSet<&str> = HashSet::new();
        let mut nodes: Vec<String> = Vec::new();
        let mut dir: Option<String> = None;
        for entry in list {
            match entry {
                DocItem::One(s) => add(s, &mut seen, &mut nodes),
                DocItem::Dir(d) => dir = Some((*d).to_string()),
                DocItem::Many(v) => v.iter().for_each(|s| add(s, &mut seen, &mut nodes)),
            }
        }
        if dir.is_none() && self.inherit_dir {
            dir = Some(self.direction.clone());
        }
        (nodes, dir)
    }

    /// v12 `addSubGraph` for `flow`: `id_text` is the id as written (none for an anonymous flow),
    /// `title` the bracketed title. Returns the flow id.
    pub fn add_flow(&mut self, id_text: Option<&str>, list: &[DocItem], title: Option<&Label>) -> String {
        let (node_list, dir) = self.listed(list);
        let id = match id_text {
            Some(t) => trim(t).to_string(),
            None => format!("subGraph{}", self.sub_count),
        };
        self.sub_count += 1;
        // a node belongs to the first flow that lists it; a flow never contains itself, nor a
        // node written in a `global` block
        let nodes: Vec<String> = node_list.into_iter().filter(|n| *n != id && !self.global_set.contains(n) && !self.members.contains(n)).collect();
        for n in &nodes {
            self.members.insert(n.clone());
        }
        let title_text = trim(title.map_or("", |t| &t.text)).to_string();
        if let Some(&fi) = self.flow_idx.get(&id) {
            // an id opened again merges into the first; its last title and direction win
            let f = &mut self.flows[fi];
            f.nodes.extend(nodes);
            if !title_text.is_empty() {
                f.title = title_text;
            }
            if dir.is_some() {
                f.dir = dir;
            }
            return id;
        }
        let flow = Flow {
            id: id.clone(),
            title: title_text,
            label_type: title.map_or(LabelType::Markdown, |t| t.ty),
            nodes,
            classes: Vec::new(),
            styles: Vec::new(),
            dir,
            metadata: None,
            collapsed: false,
            parent: None,
            collapsed_into: None,
        };
        self.flow_idx.insert(id.clone(), self.flows.len());
        self.flows.push(flow);
        id
    }

    /// v12 `addGlobal`: the ids written in the block belong to no flow
    pub fn add_global(&mut self, list: &[DocItem]) {
        let add = |s: &str, me: &mut Builder| {
            let id = trim(s);
            if !id.is_empty() && me.global_set.insert(id.to_string()) {
                me.global_nodes.push(id.to_string());
            }
        };
        for item in list {
            match item {
                DocItem::One(s) => add(s, self),
                DocItem::Many(v) => {
                    for s in v {
                        add(s, self);
                    }
                }
                DocItem::Dir(_) => {}
            }
        }
    }

    /// v12 `addConnector`: a connector record, which replaces a vertex of the same id (in its
    /// place); its title is the id unless one is given. Returns the id.
    pub fn add_connector(&mut self, name: &str, title: Option<&Label>) -> String {
        let id = trim(name);
        if id.is_empty() {
            return String::new();
        }
        let t = trim(title.map_or("", |t| &t.text)).to_string();
        let label_type = match title {
            Some(l) if !t.is_empty() => l.ty,
            _ => LabelType::Text,
        };
        if let Some(&vi) = self.vidx.get(id) {
            if self.vertices[vi].connector {
                if !t.is_empty() {
                    self.vertices[vi].text = t;
                    self.vertices[vi].label_type = label_type;
                }
                return id.to_string();
            }
        }
        let mut c = Self::new_vertex(id);
        c.text = if t.is_empty() { id.to_string() } else { t };
        c.label_type = label_type;
        c.kind = Kind::Connector;
        c.connector = true;
        match self.vidx.get(id) {
            Some(&vi) => self.vertices[vi] = c,
            None => {
                self.vidx.insert(id.to_string(), self.vertices.len());
                self.vertices.push(c);
            }
        }
        self.connector_ids.push(id.to_string());
        id.to_string()
    }

    /// v12's `getData` rules, run once at the end: the collapsed flows hide what they hold; each
    /// id gets the flow that lists it as its parent, except where that closes a cycle (reported,
    /// the assignment dropped); every vertex drawn is checked for a removed or unsupported shape
    pub fn finish(&mut self) {
        if !self.global_set.is_empty() {
            let g = &self.global_set;
            for f in &mut self.flows {
                if f.nodes.iter().any(|n| g.contains(n)) {
                    f.nodes.retain(|n| !g.contains(n));
                }
            }
        }
        for v in &mut self.vertices {
            if !v.connector {
                v.kind = vertex_kind(v.r#type.as_deref());
            }
        }
        let into = collapsed_into(&self.flows, &self.flow_idx);
        let mut cycles: Vec<(String, String)> = Vec::new();
        let parent = containment(&self.flows, &into, &mut cycles);
        for (flow, id) in cycles {
            self.findings.push(Finding {
                id: "CONTAINMENT_VIOLATION",
                severity: "warning",
                message: format!("Container \"{flow}\" cannot contain \"{id}\" because \"{id}\" already contains it. The nesting that would close the loop is dropped."),
                node_id: id,
            });
        }
        for f in &mut self.flows {
            f.parent = parent.get(&f.id).cloned();
            f.collapsed_into = into.get(&f.id);
        }
        for v in &mut self.vertices {
            v.parent = parent.get(&v.id).cloned();
            let c = into.get(&v.id);
            let (shape, name, problem) = drawn_shape(v.r#type.as_deref());
            v.shape = shape;
            // v12 checked the nodes it drew: not hidden ones, nor a flow's own id
            let hidden = c.is_some();
            v.collapsed_into = c;
            if let Some(p) = problem {
                if hidden || self.flow_idx.contains_key(&v.id) {
                    continue;
                }
                let removed = p == "removed";
                self.findings.push(Finding {
                    id: if removed { "SHAPE_REMOVED" } else { "SHAPE_UNSUPPORTED" },
                    severity: "warning",
                    message: if removed {
                        format!("shape \"{name}\" was removed in v0.8.1, using \"roundedRect\"")
                    } else {
                        format!("shape \"{name}\" is not supported, using \"roundedRect\"")
                    },
                    node_id: v.id.clone(),
                });
            }
        }
    }

    pub fn into_document(mut self, title: Option<String>) -> Document {
        let mut vertices = Vec::with_capacity(self.vertices.len());
        for v in std::mem::take(&mut self.vertices) {
            match self.flow_idx.get(&v.id) {
                None => vertices.push(v),
                Some(&fi) => {
                    // a vertex with a flow's id is that flow's group node: its styles and
                    // classes are the flow's
                    self.flows[fi].styles = v.styles;
                    self.flows[fi].classes = v.classes;
                }
            }
        }
        Document {
            direction: self.direction,
            vertices,
            edges: self.edges,
            flows: self.flows,
            connectors: self.connector_ids,
            globals: self.global_nodes,
            default_interpolate: self.default_interpolate,
            default_style: self.default_style,
            classes: self.classes,
            tooltips: self.tooltips,
            links: self.links,
            callbacks: self.callbacks,
            title,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            findings: self.findings,
        }
    }
}

/// the end of `id`'s chain of links, with path compression
fn root_of(links: &mut FxMap<String, String>, id: &str) -> String {
    let mut r = id.to_string();
    while let Some(n) = links.get(&r) {
        r = n.clone();
    }
    let mut x = id.to_string();
    while x != r {
        let next = links.get(&x).cloned().unwrap();
        links.insert(x, r.clone());
        x = next;
    }
    r
}

/// The outermost collapsed flow of an id.
pub(crate) struct Into {
    hidden: FxMap<String, String>,
    redirect: std::cell::RefCell<FxMap<String, String>>,
}

impl Into {
    fn get(&self, id: &str) -> Option<String> {
        let h = self.hidden.get(id)?;
        Some(root_of(&mut self.redirect.borrow_mut(), h))
    }
}

/// v12's `collectDescendants`: each collapsed flow not hidden yet, in v12's order, hides what it
/// holds (itself excepted)
fn collapsed_into(flows: &[Flow], flow_idx: &FxMap<String, usize>) -> Into {
    let mut hidden: FxMap<String, String> = FxMap::default();
    let mut roots: HashSet<String> = HashSet::new();
    let mut redirect: FxMap<String, String> = FxMap::default();
    for flow in flows {
        if !flow.collapsed || hidden.contains_key(&flow.id) {
            continue;
        }
        let root = flow.id.clone();
        roots.insert(root.clone());
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = vec![root.clone()];
        while let Some(at) = stack.pop() {
            if !seen.insert(at.clone()) {
                continue;
            }
            if at != root && roots.contains(&at) {
                redirect.insert(at, root.clone());
                continue;
            }
            let Some(&fi) = flow_idx.get(&at) else { continue };
            for child in flows[fi].nodes.iter().rev() {
                if *child == root || seen.contains(child) {
                    continue;
                }
                hidden.insert(child.clone(), root.clone());
                stack.push(child.clone());
            }
        }
    }
    Into { hidden, redirect: std::cell::RefCell::new(redirect) }
}

/// v12's parent assignment: the flows last first, hidden ones left out, each member's parent the
/// flow that lists it, unless the member is already the flow's ancestor
fn containment(flows: &[Flow], into: &Into, cycles: &mut Vec<(String, String)>) -> FxMap<String, String> {
    let mut parent: FxMap<String, String> = FxMap::default();
    let mut up: FxMap<String, String> = FxMap::default();
    for flow in flows.iter().rev() {
        if into.get(&flow.id).is_some() {
            continue;
        }
        for id in &flow.nodes {
            let top = root_of(&mut up, &flow.id);
            if top == *id {
                cycles.push((flow.id.clone(), id.clone()));
                continue;
            }
            parent.insert(id.clone(), flow.id.clone());
            up.insert(id.clone(), top);
        }
    }
    parent
}
