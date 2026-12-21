//! c4-beta diagrams end to end: Mermaid text -> model -> layered layout -> SVG.
//!
//! What Mermaid 13 draws for `c4-beta` (its `beta/` folder: the elements measured with legacy C4's
//! shapes and text rules, laid out by the layered engine with a boundary as a frame around its
//! members at any depth, painted by legacy C4's painters): an element is an outline on the page
//! (a person's head over a body, a rounded box, a cylinder for `shape:cylinder`) in its kind's
//! colour, a boundary a frame with its header along the top, a relation an orthogonal line with
//! 10 px arrowheads and its label in a small rounded tag, and a legend under the drawing with a
//! row for each kind and each styled tag. Not ported: the engine's exact routing (the layered
//! engine of this crate routes), hand-drawn looks, and text output.

use std::collections::HashMap;
use std::fmt::Write;

use super::Document;
use crate::c4::draw::{Tm, Txt, arrowhead, esc, measure, n, plain, text_at};
use crate::c4::layout::*;
use crate::layered;
use crate::look::{Look, parse_color, readable};
use crate::text::Metrics;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
}

const NODE_SPACING: f32 = 80.0;
const RANK_SPACING: f32 = 60.0;
const EDGE_SPACING: f32 = 20.0;
const HEAD_GAP: f64 = 16.0;
const HEAD_CLEAR: f64 = 4.0;
/// room a frame keeps between its edge and what it holds (the layered engine pads all four sides)
const FRAME_PAD: f64 = 40.0;
const LEGEND_GAP: f64 = 24.0;
const SWATCH: f64 = 12.0;
const SWATCH_GAP: f64 = 6.0;
const ROW_GAP: f64 = 6.0;
const CORNER: f64 = 8.0;

struct Cfg {
    padding: f64,
    shape_padding: f64,
    width: f64,
    wrap: bool,
    wrap_all: bool,
    use_max_width: bool,
    show_stereotypes: bool,
    hide_stereotypes: Vec<String>,
    person_wrap: Option<f64>,
    font: serde_json::Map<String, serde_json::Value>,
}

fn num(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite())
}

fn cfg_of(src: &str) -> Cfg {
    let mut c = Cfg { padding: 10.0, shape_padding: 20.0, width: 216.0, wrap: true, wrap_all: false, use_max_width: true, show_stereotypes: true, hide_stereotypes: vec![], person_wrap: None, font: Default::default() };
    if !(src.contains("c4") || src.contains("wrap") || src.contains("useMaxWidth")) {
        return c;
    }
    let mut c4 = serde_json::Map::new();
    let mut beta = serde_json::Map::new();
    let mut root_wrap = None;
    for cfg in crate::flowchart::configs(src) {
        if let Some(serde_json::Value::Bool(b)) = cfg.get("wrap") {
            root_wrap = Some(*b);
        }
        for (key, into) in [("c4", &mut c4), ("c4beta", &mut beta)] {
            if let Some(serde_json::Value::Object(m)) = cfg.get(key) {
                for (k, v) in m {
                    into.insert(k.clone(), v.clone());
                }
            }
        }
    }
    let len = |m: &serde_json::Map<String, serde_json::Value>, k: &str| m.get(k).and_then(num).filter(|n| *n >= 0.0);
    if let Some(v) = len(&beta, "diagramPadding") {
        c.padding = v;
    }
    if let Some(v) = len(&c4, "c4ShapePadding") {
        c.shape_padding = v;
    }
    if let Some(v) = len(&c4, "width") {
        c.width = v;
    }
    c.person_wrap = len(&beta, "personWrappingWidth");
    c.use_max_width = !matches!(beta.get("useMaxWidth"), Some(serde_json::Value::Bool(false)));
    if matches!(beta.get("showStereotypes"), Some(serde_json::Value::Bool(false))) {
        c.show_stereotypes = false;
    }
    if let Some(serde_json::Value::Array(a)) = beta.get("hideStereotypes") {
        c.hide_stereotypes = a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
    }
    let section_wrap = match c4.get("wrap") {
        Some(serde_json::Value::Bool(b)) => *b,
        _ => true,
    };
    c.wrap = root_wrap.unwrap_or(section_wrap);
    c.wrap_all = root_wrap == Some(true);
    c.font = c4;
    c
}

impl Cfg {
    fn font_size(&self, prefix: &str, default: f64) -> f64 {
        match self.font.get(&format!("{prefix}FontSize")) {
            Some(v) => num(v).or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches("px").parse::<f64>().ok())).filter(|s| *s > 0.0 && *s < 1000.0).unwrap_or(default),
            None => default,
        }
    }
}

/// CSS colour names (`parseColor` of Mermaid's core knows these)
const CSS_NAMES: &[&str] = &[
    "aliceblue", "antiquewhite", "aqua", "aquamarine", "azure", "beige", "bisque", "black", "blanchedalmond", "blue", "blueviolet", "brown", "burlywood", "cadetblue", "chartreuse", "chocolate", "coral",
    "cornflowerblue", "cornsilk", "crimson", "cyan", "darkblue", "darkcyan", "darkgoldenrod", "darkgray", "darkgreen", "darkgrey", "darkkhaki", "darkmagenta", "darkolivegreen", "darkorange", "darkorchid",
    "darkred", "darksalmon", "darkseagreen", "darkslateblue", "darkslategray", "darkslategrey", "darkturquoise", "darkviolet", "deeppink", "deepskyblue", "dimgray", "dimgrey", "dodgerblue", "firebrick",
    "floralwhite", "forestgreen", "fuchsia", "gainsboro", "ghostwhite", "gold", "goldenrod", "gray", "green", "greenyellow", "grey", "honeydew", "hotpink", "indianred", "indigo", "ivory", "khaki", "lavender",
    "lavenderblush", "lawngreen", "lemonchiffon", "lightblue", "lightcoral", "lightcyan", "lightgoldenrodyellow", "lightgray", "lightgreen", "lightgrey", "lightpink", "lightsalmon", "lightseagreen",
    "lightskyblue", "lightslategray", "lightslategrey", "lightsteelblue", "lightyellow", "lime", "limegreen", "linen", "magenta", "maroon", "mediumaquamarine", "mediumblue", "mediumorchid", "mediumpurple",
    "mediumseagreen", "mediumslateblue", "mediumspringgreen", "mediumturquoise", "mediumvioletred", "midnightblue", "mintcream", "mistyrose", "moccasin", "navajowhite", "navy", "oldlace", "olive",
    "olivedrab", "orange", "orangered", "orchid", "palegoldenrod", "palegreen", "paleturquoise", "palevioletred", "papayawhip", "peachpuff", "peru", "pink", "plum", "powderblue", "purple", "rebeccapurple",
    "red", "rosybrown", "royalblue", "saddlebrown", "salmon", "sandybrown", "seagreen", "seashell", "sienna", "silver", "skyblue", "slateblue", "slategray", "slategrey", "snow", "springgreen", "steelblue",
    "tan", "teal", "thistle", "tomato", "turquoise", "violet", "wheat", "white", "whitesmoke", "yellow", "yellowgreen", "transparent",
];

/// a style value as a colour a viewer reads, or None when it is not one (a misspelt name)
fn style_colour(v: &str) -> Option<String> {
    if let Some(h) = v.strip_prefix('#') {
        return match h.len() {
            3 | 6 if h.bytes().all(|b| b.is_ascii_hexdigit()) => Some(v.to_ascii_lowercase()),
            4 | 8 if h.bytes().all(|b| b.is_ascii_hexdigit()) => {
                let d = |i: usize, w: usize| u8::from_str_radix(&if w == 1 { format!("{0}{0}", &h[i..i + 1]) } else { h[i..i + 2].to_string() }, 16).unwrap_or(0);
                let w = if h.len() == 4 { 1 } else { 2 };
                Some(format!("rgba({},{},{},{:.3})", d(0, w), d(w, w), d(2 * w, w), d(3 * w, w) as f64 / 255.0))
            }
            _ => None,
        };
    }
    if v.contains('(') {
        return parse_color(v).map(|_| v.to_string());
    }
    let l = v.to_ascii_lowercase();
    if l == "currentcolor" {
        return Some("currentColor".into());
    }
    CSS_NAMES.contains(&l.as_str()).then_some(l)
}

/// the colours of an element kind: `(text, outline)`, light and dark (the c4-beta theme rows)
fn kind_colours(kind: &str, external: bool, dark: bool) -> (&'static str, &'static str) {
    if external {
        return if dark { ("#bfbfbf", "#b0b0b0") } else { ("#6c6c6c", "#8a8a8a") };
    }
    match (kind, dark) {
        ("person", false) => ("#08427b", "#073b6f"),
        ("person", true) => ("#449ff4", "#0a7fe5"),
        ("softwareSystem", false) => ("#1168bd", "#3c7fc0"),
        ("softwareSystem", true) => ("#51a0ec", "#3d84c7"),
        ("component", false) => ("#216ec8", "#5591ce"),
        ("component", true) => ("#6eaeed", "#96c7f7"),
        ("infrastructureNode", false) => ("#6b6b6b", "#5a5a5a"),
        ("infrastructureNode", true) => ("#9e9e9e", "#8d8d8d"),
        (_, false) => ("#296eb8", "#3c7fc0"),
        (_, true) => ("#60a0dc", "#62a3e0"),
    }
}

#[derive(Default, Clone)]
struct Said {
    fill: Option<String>,
    stroke: Option<String>,
    color: Option<String>,
    line: Option<String>,
    shape: Option<String>,
}

/// what the `style` statements for `targets` say, later keys replacing earlier ones; a colour
/// that is no colour is dropped (and named in `bad`)
fn said(doc: &Document, targets: &[&str], bad: &mut Vec<String>) -> Said {
    let mut s = Said::default();
    for t in targets {
        for st in doc.styles.iter().filter(|st| st.target == *t) {
            for e in &st.entries {
                let colour = |bad: &mut Vec<String>| {
                    let c = style_colour(&e.value);
                    if c.is_none() {
                        let m = format!("`{}:{}` in `style {}` at line {} is not a colour", e.key, e.value, st.target, st.line);
                        if !bad.contains(&m) {
                            bad.push(m);
                        }
                    }
                    c
                };
                match e.key.as_str() {
                    "fill" => s.fill = colour(bad),
                    "stroke" => s.stroke = colour(bad),
                    "color" => s.color = colour(bad),
                    "line" => s.line = Some(e.value.clone()),
                    "shape" => s.shape = Some(e.value.clone()),
                    _ => {}
                }
            }
        }
    }
    s
}

const STEREOTYPES: [(&str, &str); 7] = [
    ("person", "Person"),
    ("softwareSystem", "Software System"),
    ("container", "Container"),
    ("component", "Component"),
    ("infrastructureNode", "Infrastructure Node"),
    ("group", "Group"),
    ("deploymentNode", "Deployment Node"),
];

fn stereotype(kind: &str) -> &'static str {
    STEREOTYPES.iter().find(|(k, _)| *k == kind).map_or("Container", |(_, n)| n)
}

/// a field as drawn: backticks of a quoted markdown string removed, tags and entities decoded
fn field(markdown: &[&str], name: &str, value: &str, md: &mut bool) -> String {
    let is_md = markdown.contains(&name) && value.len() >= 2;
    if is_md {
        *md = true;
    }
    plain(if is_md { &value[1..value.len() - 1] } else { value }, is_md)
}

struct Leaf {
    sections: [Option<Txt>; 3],
    text_h: f64,
    shape: Shape,
    dx: f64,
    dy: f64,
    w: f64,
    h: f64,
    node: usize,
    /// the element's index
    el: usize,
}

struct Frame {
    header: [Option<Txt>; 3],
    head: f64,
    head_w: f64,
    cluster: usize,
    el: usize,
}

struct Rel {
    route: Vec<(f64, f64)>,
    label: Option<Txt>,
    techn: Option<Txt>,
    /// the label box: x, y, w, h
    lbox: Option<(f64, f64, f64, f64)>,
    rel: usize,
}

fn dir_of(d: &str) -> layered::Direction {
    match d {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    }
}

/// the polyline `pts` cut where it first enters `r` (x, y, w, h), from the end (`from_end`) or the
/// start; left alone when it never crosses the frame's edge
fn clip_into(pts: &mut Vec<(f32, f32)>, r: (f32, f32, f32, f32), from_end: bool) {
    if pts.len() < 2 {
        return;
    }
    let inside = |p: (f32, f32)| p.0 > r.0 && p.0 < r.0 + r.2 && p.1 > r.1 && p.1 < r.1 + r.3;
    if from_end {
        pts.reverse();
    }
    // the polyline now starts at the frame's end; walk away from it to the first point outside
    let Some(out) = pts.iter().position(|&p| !inside(p)) else {
        if from_end {
            pts.reverse();
        }
        return;
    };
    if out > 0 {
        let (a, b) = (pts[out - 1], pts[out]);
        // the crossing of segment a-b with the frame's border
        let mut best = 1.0f32;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        for (edge, lo, hi, vertical) in [(r.0, r.1, r.1 + r.3, true), (r.0 + r.2, r.1, r.1 + r.3, true), (r.1, r.0, r.0 + r.2, false), (r.1 + r.3, r.0, r.0 + r.2, false)] {
            let (d0, d1, o0, o1) = if vertical { (dx, dy, a.0, a.1) } else { (dy, dx, a.1, a.0) };
            if d0.abs() < 1e-6 {
                continue;
            }
            let t = (edge - o0) / d0;
            let at = o1 + d1 * t;
            if (0.0..=1.0).contains(&t) && at >= lo - 0.01 && at <= hi + 0.01 {
                best = best.min(t);
            }
        }
        let cut = (a.0 + dx * best, a.1 + dy * best);
        pts.drain(..out);
        pts.insert(0, cut);
    }
    if from_end {
        pts.reverse();
    }
}

/// Draw a Mermaid c4-beta diagram as SVG. `theme` is a preset name or a theme file; `fast`
/// trades layout quality for speed as in the other layered diagrams.
pub fn render(src: &str, theme: &str, fast: bool) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let look = Look::resolve(Some(theme), Some(src), "paper")?;
    let doc = super::parse_unlimited(src)?;
    let cfg = cfg_of(src);
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let mut notes: Vec<String> = vec![];
    let mut md_seen = false;
    let mut bad_colours: Vec<String> = vec![];
    let ne = doc.elements.len();
    let index: HashMap<&str, usize> = doc.elements.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();

    // ---- measuring: a leaf's three text sections and shape, a boundary's header
    let room = Room { pad: cfg.shape_padding, least: cfg.width, cyl: (24.0, 24.0), queue: (12.0, 12.0), subroutine: (28.0, 12.0) };
    let wrap_w = if cfg.wrap { (cfg.width - 2.0 * cfg.shape_padding).max(MIN_WRAP) } else { f64::INFINITY };
    let bsize = cfg.font_size("boundary", 14.0);
    let msize = cfg.font_size("message", 12.0);
    let mut leaves: Vec<Leaf> = vec![];
    let mut frames: Vec<Frame> = vec![];
    let mut shown: Vec<(usize, usize)> = vec![]; // element -> leaf or frame (0 leaf, 1 frame), index
    let mut depth: Vec<usize> = vec![0; ne];
    let mut sizes: Vec<layered::Node> = vec![];
    for (i, e) in doc.elements.iter().enumerate() {
        let md: Vec<&str> = e.markdown.to_vec();
        if let Some(p) = &e.parent {
            depth[i] = depth[index[p.as_str()]] + 1;
        }
        if e.boundary {
            let size = bsize;
            let label = measure(&tm, &field(&md, "name", &e.name, &mut md_seen), size + 2.0, f64::INFINITY, false, false);
            let tech = (!e.technology.is_empty()).then(|| field(&md, "technology", &e.technology, &mut md_seen));
            let inst = e.instances.as_deref().filter(|s| !s.is_empty()).map(|s| field(&md, "instances", s, &mut md_seen));
            let ty = match (tech, inst) {
                (Some(t), Some(x)) => Some(format!("[{t}] x{x}")),
                (Some(t), None) => Some(format!("[{t}]")),
                (None, Some(x)) => Some(format!("x{x}")),
                _ => None,
            };
            let ty = ty.and_then(|s| measure(&tm, &s, size, f64::INFINITY, false, false));
            let descr = (!e.description.is_empty()).then(|| field(&md, "description", &e.description, &mut md_seen)).and_then(|d| measure(&tm, &d, (size - 2.0).max(1.0), f64::INFINITY, false, false));
            let mut head = BOUNDARY_LABEL_TOP + label.as_ref().map_or(0.0, |t| t.h);
            if let Some(t) = &ty {
                head += BOUNDARY_TYPE_GAP + t.h;
            }
            if let Some(t) = &descr {
                head += BOUNDARY_DESCR_GAP + t.h;
            }
            head += HEAD_GAP;
            let head_w = [&label, &ty, &descr].iter().map(|t| t.as_ref().map_or(0.0, |t| t.w)).fold(0.0, f64::max);
            shown.push((1, frames.len()));
            frames.push(Frame { header: [label, ty, descr], head, head_w, cluster: frames.len(), el: i });
            continue;
        }
        let size = cfg.font_size(
            match e.kind.as_str() {
                "person" => "person",
                "softwareSystem" => "system",
                "component" | "infrastructureNode" => "component",
                _ => "container",
            },
            14.0,
        );
        let name = field(&md, "name", &e.name, &mut md_seen);
        let hidden = !cfg.show_stereotypes || cfg.hide_stereotypes.iter().any(|k| *k == e.kind);
        let ty = {
            let tech = (!e.technology.is_empty()).then(|| field(&md, "technology", &e.technology, &mut md_seen)).filter(|t| !t.trim().is_empty());
            match (hidden, tech) {
                (false, Some(t)) => format!("[{}: {t}]", stereotype(&e.kind)),
                (false, None) => format!("[{}]", stereotype(&e.kind)),
                (true, Some(t)) => format!("[{t}]"),
                (true, None) => String::new(),
            }
        };
        let descr = (!e.description.is_empty()).then(|| field(&md, "description", &e.description, &mut md_seen));
        let ww = if e.kind == "person" { cfg.person_wrap.unwrap_or(wrap_w) } else { wrap_w };
        let sections = [measure(&tm, &name, size, ww, false, false), measure(&tm, &ty, size * TYPE_SCALE, ww, false, false), descr.and_then(|d| measure(&tm, &d, size * DESCR_SCALE, ww, false, false))];
        let (mut tw, mut text_h, mut count) = (0.0f64, 0.0, 0);
        for s in sections.iter().flatten() {
            tw = tw.max(s.w);
            text_h += s.h;
            count += 1;
        }
        text_h += (count as f64 - 1.0).max(0.0) * SECTION_GAP;
        let styled = said(&doc, &std::iter::once(e.kind.as_str()).chain(e.tags.iter().map(String::as_str)).collect::<Vec<_>>(), &mut bad_colours);
        let shape = if styled.shape.as_deref() == Some("cylinder") {
            Shape::Cyl
        } else if e.kind == "person" {
            Shape::Person
        } else {
            Shape::Rounded
        };
        let (w, h, dx, dy) = shape_size(shape, tw, text_h, &room);
        shown.push((0, leaves.len()));
        sizes.push(layered::Node { w: w as f32, h: h as f32 });
        leaves.push(Leaf { sections, text_h, shape, dx, dy, w, h, node: sizes.len() - 1, el: i });
    }

    // ---- relations: which ends are boundaries (they get an anchor node inside their frame)
    let known = |s: &str| index.contains_key(s);
    let rel_ix: Vec<usize> = (0..doc.relations.len()).filter(|&r| known(&doc.relations[r].from) && known(&doc.relations[r].to)).collect();
    // a relation to a boundary is drawn to one of its members and cut at the frame; a boundary
    // with no member at all gets a node of its own
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, e) in doc.elements.iter().enumerate() {
        if e.boundary {
            continue;
        }
        let mut cur = e.parent.as_deref().map(|p| index[p]);
        while let Some(c) = cur {
            let m = members.entry(c).or_default();
            if m.len() < 2 {
                m.push(i);
            }
            cur = doc.elements[c].parent.as_deref().map(|p| index[p]);
        }
    }
    let mut anchor: HashMap<usize, usize> = HashMap::new();
    for &r in &rel_ix {
        for end in [&doc.relations[r].from, &doc.relations[r].to] {
            let i = index[end.as_str()];
            if doc.elements[i].boundary && !members.contains_key(&i) && !anchor.contains_key(&i) {
                sizes.push(layered::Node { w: 2.0, h: 2.0 });
                anchor.insert(i, sizes.len() - 1);
            }
        }
    }
    // the node a relation end `i` is drawn to, the other end being `other`
    let node_of = |i: usize, other: usize| -> usize {
        match shown[i] {
            (0, l) => leaves[l].node,
            _ => match members.get(&i) {
                Some(m) => {
                    let pick = m.iter().copied().find(|&x| x != other).unwrap_or(m[0]);
                    leaves[shown[pick].1].node
                }
                None => anchor[&i],
            },
        }
    };
    let dynamic = doc.kind == "dynamic";
    let mut rel_text: Vec<(Option<Txt>, Option<Txt>)> = Vec::with_capacity(doc.relations.len());
    let rel_wrap = if cfg.wrap_all { NARROW } else { f64::INFINITY };
    for r in &doc.relations {
        let md: Vec<&str> = r.markdown.to_vec();
        let mut label = field(&md, "description", &r.description, &mut md_seen);
        if let (true, Some(s)) = (dynamic, r.step) {
            label = format!("{s}. {label}");
        }
        let techn = (!r.technology.is_empty()).then(|| format!("[{}]", field(&md, "technology", &r.technology, &mut md_seen)));
        rel_text.push((measure(&tm, &label, msize, rel_wrap, false, false), techn.and_then(|t| measure(&tm, &t, msize, rel_wrap, false, true))));
    }
    let edges: Vec<layered::Edge> = rel_ix
        .iter()
        .map(|&r| {
            let (l, t) = &rel_text[r];
            let label = (l.is_some() || t.is_some()).then(|| {
                let w = l.iter().chain(t.iter()).map(|x| x.w).fold(0.0, f64::max) + LABEL_ROOM_X;
                let h = l.iter().chain(t.iter()).map(|x| x.h).sum::<f64>() + LABEL_ROOM_Y;
                (w as f32, h as f32)
            });
            let (a, b) = (index[doc.relations[r].from.as_str()], index[doc.relations[r].to.as_str()]);
            layered::Edge { from: node_of(a, b), to: node_of(b, a), label, min_len: 1 }
        })
        .collect();

    let mut clusters: Vec<layered::Cluster> = frames
        .iter()
        .map(|f| layered::Cluster { nodes: vec![], children: vec![], pad: FRAME_PAD as f32, title: (f.head_w as f32, (f.head - FRAME_PAD).max(0.0) as f32) })
        .collect();
    for (i, e) in doc.elements.iter().enumerate() {
        let Some(p) = &e.parent else { continue };
        let pc = match shown[index[p.as_str()]] {
            (1, f) => frames[f].cluster,
            _ => continue,
        };
        match shown[i] {
            (0, l) => clusters[pc].nodes.push(leaves[l].node),
            (_, f) => clusters[pc].children.push(frames[f].cluster),
        }
    }
    for (&i, &node) in &anchor {
        let f = shown[i].1;
        clusters[frames[f].cluster].nodes.push(node);
    }
    let params = layered::Params { direction: dir_of(doc.direction), node_gap: NODE_SPACING, rank_gap: RANK_SPACING, edge_gap: EDGE_SPACING, fast, ..Default::default() };
    let t2 = crate::clock::Instant::now();
    let lay = layered::layout(&sizes, &edges, &clusters, &params);

    let frame_rect = |i: usize| -> (f32, f32, f32, f32) { lay.clusters[frames[shown[i].1].cluster] };
    let inside_frame = |ri: usize, e: usize| -> bool {
        // element `e` lies in the frame of element `ri` (or is it)
        let mut cur = Some(e);
        while let Some(c) = cur {
            if c == ri {
                return true;
            }
            cur = doc.elements[c].parent.as_deref().map(|p| index[p]);
        }
        false
    };
    let mut rels: Vec<Rel> = Vec::with_capacity(rel_ix.len());
    for (k, &r) in rel_ix.iter().enumerate() {
        let (a, b) = (index[doc.relations[r].from.as_str()], index[doc.relations[r].to.as_str()]);
        let mut pts = lay.routes[k].clone();
        if doc.elements[a].boundary && !inside_frame(a, b) {
            clip_into(&mut pts, frame_rect(a), false);
        }
        if doc.elements[b].boundary && !inside_frame(b, a) {
            clip_into(&mut pts, frame_rect(b), true);
        }
        let pts = stepped(&pts, matches!(params.direction, layered::Direction::LR | layered::Direction::RL));
        let (l, t) = rel_text[r].clone();
        let lbox = lay.labels[k].zip(edges[k].label).map(|((x, y), (w, h))| (x as f64, y as f64, w as f64, h as f64));
        rels.push(Rel { route: pts.iter().map(|&(x, y)| (x as f64, y as f64)).collect(), label: l, techn: t, lbox, rel: r });
    }

    struct Row {
        label: Txt,
        fill: String,
        stroke: String,
    }
    let mut rows: Vec<Row> = vec![];
    if doc.legend {
        let dark = look.dark;
        let mut seen: Vec<String> = vec![];
        for e in doc.elements.iter().filter(|e| !e.boundary) {
            let external = e.tags.iter().any(|t| t == "external");
            let name = if external { format!("External {}", stereotype(&e.kind)) } else { stereotype(&e.kind).to_string() };
            if seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            let s = said(&doc, &[e.kind.as_str()], &mut bad_colours);
            let (_, stroke) = kind_colours(&e.kind, external, dark);
            if let Some(label) = measure(&tm, &name, msize, f64::INFINITY, false, false) {
                rows.push(Row { label, fill: s.fill.clone().unwrap_or_else(|| look.bg.clone()), stroke: s.stroke.or(s.fill).unwrap_or_else(|| stroke.to_string()) });
            }
        }
        let used: Vec<&str> = doc.elements.iter().flat_map(|e| e.tags.iter()).chain(doc.relations.iter().flat_map(|r| r.tags.iter())).map(String::as_str).collect();
        let mut tags: Vec<&str> = vec![];
        for st in &doc.styles {
            if used.contains(&st.target.as_str()) && !tags.contains(&st.target.as_str()) {
                tags.push(&st.target);
            }
        }
        for t in tags {
            let s = said(&doc, &[t], &mut bad_colours);
            if s.fill.is_none() && s.stroke.is_none() {
                continue;
            }
            if let Some(label) = measure(&tm, t, msize, f64::INFINITY, false, false) {
                rows.push(Row { label, fill: s.fill.clone().unwrap_or_else(|| "none".into()), stroke: s.stroke.or(s.fill).unwrap_or_else(|| look.text.clone()) });
            }
        }
    }
    let legend_title = (!rows.is_empty()).then(|| measure(&tm, "Legend", bsize, f64::INFINITY, false, false)).flatten();
    let legend_w = legend_title.as_ref().map_or(0.0, |t| t.w.max(SWATCH + SWATCH_GAP + rows.iter().map(|r| r.label.w).fold(0.0, f64::max)));
    let legend_h = legend_title.as_ref().map_or(0.0, |t| t.h + rows.iter().map(|r| ROW_GAP + r.label.h.max(SWATCH)).sum::<f64>());
    if md_seen {
        notes.push("markdown labels are drawn as plain text".into());
    }
    if !bad_colours.is_empty() {
        notes.push(format!("not a colour, so the theme colour is drawn instead: {}", bad_colours.join(", ")));
    }

    // ---- boundary headers slide along the frame's top, clear of lines and labels
    let lines: Vec<&Vec<(f64, f64)>> = rels.iter().map(|r| &r.route).collect();
    let label_boxes: Vec<(f64, f64, f64, f64)> = rels.iter().filter_map(|r| r.lbox).collect();
    let mut head_centre: Vec<f64> = vec![0.0; frames.len()];
    for (fi, f) in frames.iter().enumerate() {
        let (x, y, w, _h) = lay.clusters[f.cluster];
        let (x, y, w) = (x as f64, y as f64, w as f64);
        let band = (y + BOUNDARY_LABEL_TOP, y + f.head - HEAD_GAP);
        let mut blocked: Vec<(f64, f64)> = vec![];
        for l in &lines {
            for s in l.windows(2) {
                if let Some(sp) = segment_span(s[0], s[1], band.0, band.1) {
                    blocked.push(sp);
                }
            }
        }
        for b in &label_boxes {
            if b.1 < band.1 && b.1 + b.3 > band.0 {
                blocked.push((b.0, b.0 + b.2));
            }
        }
        let blocked: Vec<(f64, f64)> = blocked.into_iter().map(|(a, b)| (a - HEAD_CLEAR, b + HEAD_CLEAR)).collect();
        head_centre[fi] = header_centre((x + BOUNDARY_HEAD_PAD_X, x + w - BOUNDARY_HEAD_PAD_X), f.head_w, &blocked, x + w / 2.0);
    }

    let title = doc.title.as_deref().and_then(|t| measure(&tm, &plain(t, false), 16.0, f64::INFINITY, false, false));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |x: f64, y: f64, w: f64, h: f64| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    };
    for &(x, y, w, h) in &lay.clusters {
        grow(x as f64, y as f64, w as f64, h as f64);
    }
    for l in &leaves {
        let (x, y) = lay.pos[l.node];
        grow(x as f64, y as f64, l.w, l.h);
    }
    for r in &rels {
        for p in &r.route {
            grow(p.0, p.1, 0.0, 0.0);
        }
        if let Some((x, y, w, h)) = r.lbox {
            grow(x, y, w, h);
        }
    }
    if x0 == f64::INFINITY {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }
    let content_w = (x1 - x0).max(title.as_ref().map_or(0.0, |t| t.w)).max(legend_w);
    let title_row = if title.is_some() { TITLE_ROW } else { 0.0 };
    let legend_row = if legend_title.is_some() { LEGEND_GAP + legend_h } else { 0.0 };
    let ox = cfg.padding - x0 + (content_w - (x1 - x0)) / 2.0;
    let oy = cfg.padding + title_row - y0;
    let width = content_w + 2.0 * cfg.padding;
    let height = title_row + (y1 - y0) + legend_row + 2.0 * cfg.padding;
    let t3 = crate::clock::Instant::now();

    let mut o = String::with_capacity(2048 + leaves.len() * 900 + rels.len() * 700);
    o.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"mermaid mermaid-c4beta\" role=\"img\" aria-roledescription=\"c4beta\" viewBox=\"0 0 ");
    n(&mut o, width);
    o.push(' ');
    n(&mut o, height);
    if cfg.use_max_width {
        o.push_str("\" width=\"100%\" style=\"max-width:");
        n(&mut o, width);
        o.push_str("px\" font-family=\"");
    } else {
        o.push_str("\" width=\"");
        n(&mut o, width);
        o.push_str("\" height=\"");
        n(&mut o, height);
        o.push_str("\" font-family=\"");
    }
    esc(&look.font, &mut o);
    o.push_str("\">");
    if !doc.acc_title.trim().is_empty() {
        o.push_str("<title>");
        esc(doc.acc_title.trim(), &mut o);
        o.push_str("</title>");
    }
    if !doc.acc_descr.trim().is_empty() {
        o.push_str("<desc>");
        esc(doc.acc_descr.trim(), &mut o);
        o.push_str("</desc>");
    }
    o.push_str("<rect x=\"0\" y=\"0\" width=\"");
    n(&mut o, width);
    o.push_str("\" height=\"");
    n(&mut o, height);
    let _ = write!(o, "\" fill=\"{}\"/>", look.bg);
    if let Some(t) = &title {
        text_at(&mut o, t, cfg.padding + content_w / 2.0, cfg.padding + (TITLE_ROW - t.h) / 2.0, "c4-title", &look.text, None);
    }
    // boundaries, parents first (the model lists a parent before its children)
    if !frames.is_empty() {
        let frame_ink = readable(&crate::look::mix(&look.text, &look.bg, 0.7), &look.bg, 3.0);
        o.push_str("<g class=\"c4-boundaries\">");
        for (fi, f) in frames.iter().enumerate() {
            let e = &doc.elements[f.el];
            let (x, y, w, h) = lay.clusters[f.cluster];
            let s = said(&doc, &std::iter::once(e.kind.as_str()).chain(e.tags.iter().map(String::as_str)).collect::<Vec<_>>(), &mut bad_colours);
            let stroke = s.stroke.clone().or(s.fill.clone()).unwrap_or_else(|| frame_ink.clone());
            let text_c = match (s.color.as_deref().and_then(parse_color), s.fill.as_deref().and_then(parse_color)) {
                (Some(c), Some(f)) => readable(&c, &f, 4.5),
                (Some(c), None) => readable(&c, &look.bg, 4.5),
                (None, Some(f)) => look.on(&f),
                (None, None) => frame_ink.clone(),
            };
            let _ = write!(o, "<g class=\"c4-boundary c4-{}\" data-id=\"", e.kind);
            esc(&e.id, &mut o);
            o.push_str("\"><rect x=\"");
            n(&mut o, x as f64 + ox);
            o.push_str("\" y=\"");
            n(&mut o, y as f64 + oy);
            o.push_str("\" width=\"");
            n(&mut o, w as f64);
            o.push_str("\" height=\"");
            n(&mut o, h as f64);
            o.push_str("\" rx=\"2.5\" fill=\"");
            o.push_str(s.fill.as_deref().unwrap_or("none"));
            o.push_str("\" stroke=\"");
            esc(&stroke, &mut o);
            o.push_str("\" stroke-width=\"1\"");
            o.push_str(" stroke-dasharray=\"7 7\"");
            o.push_str("/>");
            let cx = head_centre[fi] + ox;
            let mut ty = y as f64 + oy + BOUNDARY_LABEL_TOP;
            let gaps = [0.0, BOUNDARY_TYPE_GAP, BOUNDARY_DESCR_GAP];
            for (k, (t, class)) in f.header.iter().zip(["c4-boundary-label", "c4-boundary-type", "c4-boundary-descr"]).enumerate() {
                if let Some(t) = t {
                    ty += gaps[k];
                    text_at(&mut o, t, cx, ty, class, &text_c, Some(&e.id));
                    ty += t.h;
                }
            }
            o.push_str("</g>");
        }
        o.push_str("</g>");
    }
    // elements
    if !leaves.is_empty() {
        o.push_str("<g class=\"c4-elements\">");
        for l in &leaves {
            let e = &doc.elements[l.el];
            let external = e.tags.iter().any(|t| t == "external");
            let (text0, stroke0) = kind_colours(&e.kind, external, look.dark);
            let s = said(&doc, &std::iter::once(e.kind.as_str()).chain(e.tags.iter().map(String::as_str)).collect::<Vec<_>>(), &mut bad_colours);
            let fill = s.fill.clone().unwrap_or_else(|| look.bg.clone());
            let stroke = s.stroke.clone().or(s.fill.clone()).unwrap_or_else(|| readable(stroke0, &look.bg, 3.0));
            let ink = match (s.color.as_deref().and_then(parse_color), s.fill.as_deref().and_then(parse_color)) {
                (Some(c), Some(f)) => readable(&c, &f, 4.5),
                (Some(c), None) => readable(&c, &look.bg, 4.5),
                (None, Some(f)) => look.on(&f),
                (None, None) => readable(text0, &look.bg, 4.5),
            };
            let (x, y) = lay.pos[l.node];
            draw_leaf(&mut o, e, l, (x as f64 + ox, y as f64 + oy), &fill, &stroke, &ink, external);
        }
        o.push_str("</g>");
    }
    // relations
    if !rels.is_empty() {
        o.push_str("<g class=\"c4-relations\">");
        for r in &rels {
            let rel = &doc.relations[r.rel];
            let s = said(&doc, &rel.tags.iter().map(String::as_str).collect::<Vec<_>>(), &mut bad_colours);
            draw_relation(&mut o, rel, r, (ox, oy), &s, &look);
        }
        o.push_str("</g>");
    }
    if let Some(t) = &legend_title {
        let (lx, ly) = (cfg.padding, cfg.padding + title_row + (y1 - y0) + LEGEND_GAP);
        o.push_str("<g class=\"c4-legend\">");
        text_at(&mut o, &Txt { lines: t.lines.clone(), ..t.clone() }, lx + t.w / 2.0, ly, "c4-legend-title", &look.text, None);
        let mut y = ly + t.h;
        for r in &rows {
            y += ROW_GAP;
            let h = r.label.h.max(SWATCH);
            let _ = write!(o, "<rect x=\"");
            n(&mut o, lx);
            o.push_str("\" y=\"");
            n(&mut o, y + (h - SWATCH) / 2.0);
            let _ = write!(o, "\" width=\"{SWATCH}\" height=\"{SWATCH}\" rx=\"2\" fill=\"");
            esc(&r.fill, &mut o);
            o.push_str("\" stroke=\"");
            esc(&r.stroke, &mut o);
            o.push_str("\" stroke-width=\"2\"/>");
            text_at(&mut o, &r.label, lx + SWATCH + SWATCH_GAP + r.label.w / 2.0, y + (h - r.label.h) / 2.0, "c4-legend-row", &look.text, None);
            y += h;
        }
        o.push_str("</g>");
    }
    o.push_str("</svg>");
    if !bad_colours.is_empty() && notes.len() < 2 {
        notes.push(format!("not a colour, so the theme colour is drawn instead: {}", bad_colours.join(", ")));
    }
    let t4 = crate::clock::Instant::now();
    Ok(Rendered { svg: o, notes, phases: ((t2 - t0).as_secs_f64() * 1e3, (t3 - t2).as_secs_f64() * 1e3, (t4 - t3).as_secs_f64() * 1e3) })
}

/// the route with every slanted stretch made of two straight ones and a step across the middle
/// (the engine's `stepped` routing): vertical, across, vertical; or, laid out sideways, the other way
fn stepped(pts: &[(f32, f32)], sideways: bool) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len() * 2);
    for (i, &p) in pts.iter().enumerate() {
        if i > 0 {
            let a = pts[i - 1];
            if (p.0 - a.0).abs() > 0.5 && (p.1 - a.1).abs() > 0.5 {
                if sideways {
                    let m = (a.0 + p.0) / 2.0;
                    out.push((m, a.1));
                    out.push((m, p.1));
                } else {
                    let m = (a.1 + p.1) / 2.0;
                    out.push((a.0, m));
                    out.push((p.0, m));
                }
            }
        }
        out.push(p);
    }
    out
}

/// the x stretch where the segment a-b lies within the band `y0..y1`
fn segment_span(a: (f64, f64), b: (f64, f64), y0: f64, y1: f64) -> Option<(f64, f64)> {
    if a.1 == b.1 {
        return (a.1 >= y0 && a.1 <= y1).then(|| (a.0.min(b.0), a.0.max(b.0)));
    }
    let ta = (y0 - a.1) / (b.1 - a.1);
    let tb = (y1 - a.1) / (b.1 - a.1);
    let lo = ta.min(tb).max(0.0);
    let hi = ta.max(tb).min(1.0);
    if lo > hi {
        return None;
    }
    let (xa, xb) = (a.0 + (b.0 - a.0) * lo, a.0 + (b.0 - a.0) * hi);
    Some((xa.min(xb), xa.max(xb)))
}

/// the centre for a header `width` wide inside `span`: `preferred` when it is clear, else the
/// clear centre nearest it; `preferred` again when no stretch is wide enough
fn header_centre(span: (f64, f64), width: f64, blocked: &[(f64, f64)], preferred: f64) -> f64 {
    let (lo, hi) = span;
    let mut sorted = blocked.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gaps: Vec<(f64, f64)> = vec![];
    let mut from = lo;
    for (a, b) in sorted {
        if a > from {
            gaps.push((from, a.min(hi)));
        }
        from = from.max(b);
    }
    if from < hi {
        gaps.push((from, hi));
    }
    let mut best: Option<f64> = None;
    for (a, b) in gaps {
        if b - a < width {
            continue;
        }
        let c = preferred.max(a + width / 2.0).min(b - width / 2.0);
        if best.is_none_or(|v| (c - preferred).abs() < (v - preferred).abs()) {
            best = Some(c);
        }
    }
    best.unwrap_or(preferred)
}

#[allow(clippy::too_many_arguments)]
fn draw_leaf(o: &mut String, e: &super::Element, l: &Leaf, at: (f64, f64), fill: &str, stroke: &str, ink: &str, external: bool) {
    let (x, y, w, h) = (at.0, at.1, l.w, l.h);
    let _ = write!(o, "<g class=\"node c4-shape c4-{}{}\" data-id=\"", e.kind, if external { " c4-external" } else { "" });
    esc(&e.id, o);
    o.push_str("\">");
    let (mut f, mut s) = (String::new(), String::new());
    esc(fill, &mut f);
    esc(stroke, &mut s);
    let paint = format!("class=\"label-container\" fill=\"{f}\" stroke=\"{s}\" stroke-width=\"2\"");
    let line = format!("fill=\"none\" stroke=\"{s}\" stroke-width=\"2\"");
    let q = |v: f64| {
        let mut t = String::new();
        n(&mut t, v);
        t
    };
    match l.shape {
        Shape::Person => {
            let p = person_parts(x, y, w, h);
            let _ = write!(o, "<rect {paint} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"12\"/>", q(p.body.0), q(p.body.1), q(p.body.2), q(p.body.3));
            let _ = write!(o, "<circle {paint} cx=\"{}\" cy=\"{}\" r=\"{}\"/>", q(p.head.0), q(p.head.1), q(p.head.2));
        }
        Shape::Cyl => {
            let rx = w / 2.0;
            let ry = cap_ry(w).min(h / 2.0);
            let (le, r, t, bt) = (x, x + w, y + ry, y + h - ry);
            let _ = write!(o, "<path {paint} d=\"M{},{}A{},{} 0 0 1 {},{}L{},{}A{},{} 0 0 1 {},{}Z\"/>", q(le), q(t), q(rx), q(ry), q(r), q(t), q(r), q(bt), q(rx), q(ry), q(le), q(bt));
            let _ = write!(o, "<path {line} d=\"M{},{}A{},{} 0 0 0 {},{}\"/>", q(le), q(t), q(rx), q(ry), q(r), q(t));
        }
        _ => {
            let _ = write!(o, "<rect {paint} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"12\"/>", q(x), q(y), q(w), q(h));
        }
    }
    o.push_str("<g class=\"label\" data-id=\"");
    esc(&e.id, o);
    o.push_str("\">");
    let cx = x + w / 2.0 + l.dx;
    let mut ty = y + h / 2.0 + l.dy - l.text_h / 2.0;
    for (sec, class) in l.sections.iter().zip(["c4-name", "c4-type", "c4-descr"]) {
        if let Some(t) = sec {
            text_at(o, t, cx, ty, class, ink, None);
            ty += t.h + SECTION_GAP;
        }
    }
    o.push_str("</g></g>");
}

fn draw_relation(o: &mut String, rel: &super::Relation, r: &Rel, off: (f64, f64), s: &Said, look: &Look) {
    let stroke = s.stroke.clone().unwrap_or_else(|| look.text.clone());
    let pts: Vec<(f64, f64)> = r.route.iter().map(|p| (p.0 + off.0, p.1 + off.1)).collect();
    if pts.len() < 2 {
        return;
    }
    let id = format!("{}->{}", rel.from, rel.to);
    o.push_str("<g class=\"c4-relation\" data-id=\"");
    esc(&id, o);
    o.push_str("\">");
    let unit = |a: (f64, f64), b: (f64, f64)| {
        let d = (b.0 - a.0).hypot(b.1 - a.1);
        if d == 0.0 { (0.0, 0.0) } else { ((b.0 - a.0) / d, (b.1 - a.1) / d) }
    };
    let k = pts.len();
    let start_arrow = rel.start == "arrow";
    let end_arrow = rel.end == "arrow";
    let sd = unit(pts[1], pts[0]);
    let ed = unit(pts[k - 2], pts[k - 1]);
    let mut line_pts = pts.clone();
    if start_arrow {
        line_pts[0] = (pts[0].0 - sd.0 * ARROW, pts[0].1 - sd.1 * ARROW);
    }
    if end_arrow {
        line_pts[k - 1] = (pts[k - 1].0 - ed.0 * ARROW, pts[k - 1].1 - ed.1 * ARROW);
    }
    o.push_str("<path class=\"c4-rel\" d=\"M");
    n(o, line_pts[0].0);
    o.push(',');
    n(o, line_pts[0].1);
    let sg = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    for i in 1..k - 1 {
        let (prev, at, next) = (line_pts[i - 1], line_pts[i], line_pts[i + 1]);
        let (ix, iy, jx, jy) = (sg(at.0 - prev.0), sg(at.1 - prev.1), sg(next.0 - at.0), sg(next.1 - at.1));
        let rr = CORNER.min((at.0 - prev.0).hypot(at.1 - prev.1) / 2.0).min((next.0 - at.0).hypot(next.1 - at.1) / 2.0);
        let straight = (ix == jx && iy == jy) || rr <= 0.0;
        o.push('L');
        if straight {
            n(o, at.0);
            o.push(',');
            n(o, at.1);
            continue;
        }
        n(o, at.0 - ix * rr);
        o.push(',');
        n(o, at.1 - iy * rr);
        o.push('Q');
        n(o, at.0);
        o.push(',');
        n(o, at.1);
        o.push(' ');
        n(o, at.0 + jx * rr);
        o.push(',');
        n(o, at.1 + jy * rr);
    }
    o.push('L');
    n(o, line_pts[k - 1].0);
    o.push(',');
    n(o, line_pts[k - 1].1);
    o.push_str("\" fill=\"none\" stroke=\"");
    esc(&stroke, o);
    o.push_str("\" stroke-width=\"1\"");
    match s.line.as_deref() {
        Some("dashed") => o.push_str(" stroke-dasharray=\"6 4\""),
        Some("dotted") => o.push_str(" stroke-dasharray=\"2 3\""),
        _ => {}
    }
    o.push_str("/>");
    if start_arrow {
        arrowhead(o, pts[0], sd, &stroke);
    }
    if end_arrow {
        arrowhead(o, pts[k - 1], ed, &stroke);
    }
    if let Some((bx, by, bw, bh)) = r.lbox {
        let (bx, by) = (bx + off.0, by + off.1);
        o.push_str("<g class=\"edgeLabel\" data-id=\"");
        esc(&id, o);
        o.push_str("\"><rect x=\"");
        n(o, bx);
        o.push_str("\" y=\"");
        n(o, by);
        o.push_str("\" width=\"");
        n(o, bw);
        o.push_str("\" height=\"");
        n(o, bh);
        let _ = write!(o, "\" rx=\"6\" fill=\"{}\" stroke=\"", look.label_bg);
        esc(&stroke, o);
        o.push_str("\" stroke-width=\"1\"/>");
        let ink = readable(s.color.as_deref().and_then(parse_color).as_deref().unwrap_or(&look.text), &look.label_bg, 4.5);
        let mut y = by + LABEL_ROOM_Y / 2.0;
        for t in r.label.iter().chain(r.techn.iter()) {
            text_at(o, t, bx + bw / 2.0, y, "c4-label", &ink, None);
            y += t.h;
        }
        o.push_str("</g>");
    }
    o.push_str("</g>");
}
