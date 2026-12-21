//! Class diagrams end to end: Mermaid text -> model -> layered layout -> SVG.
//!
//! Boxes follow what Mermaid 13 draws: a class is up to three compartments (the name with its
//! `<<annotation>>` and generic type, the attributes, the methods) 12 px inside their borders,
//! rows 3 px apart; relationships are lines with Mermaid's own end markers; relationship labels
//! sit in small rounded tags and the two cardinalities near the ends; notes are yellow boxes tied
//! to their class by a dotted line; namespaces are boxes around their classes.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

use super::model::{Class, Member, split_class_name};
use super::{Document, Limits, parse_with};
use crate::flow::plain_label;
use crate::flowchart::LabelType;
use crate::flowdraw::{Palette, Style};
use crate::layered;
use crate::scene::{Align, Dash, Head, Kind as Sk, Scene};
use crate::text::Metrics;

const FONT: f32 = 14.0;
/// the height of one line of text (Arimo at 14 px)
const LH: f32 = 16.1;
/// space around each part of a class box, and between two member rows
const PAD: f32 = 12.0;
const ROW_GAP: f32 = 3.0;
/// distance from a row's top to its baseline
const BASE: f32 = 12.67;
/// bold text is this much wider than regular text of the same size
const BOLD: f32 = 1.05;
const BOLD_PLUS: f32 = 1.4;
const LINE_W: f32 = 2.0;

/// What [`render`] gives back.
pub struct Rendered {
    pub svg: String,
    /// things the text says that the drawing leaves out
    pub notes: Vec<String>,
    /// milliseconds spent parsing and building, laying out, and writing the SVG
    pub phases: (f64, f64, f64),
    /// the node positions as eel layout JSON, when a layout was asked for (see [`crate::pins`])
    pub layout: Option<String>,
}

/// text widths from the real font; ASCII is looked up in a table
struct Tm<'a> {
    asc: [f32; 128],
    m: &'a Metrics<'a>,
}

impl<'a> Tm<'a> {
    fn new(m: &'a Metrics<'a>) -> Self {
        let mut asc = [0.0; 128];
        let mut b = [0u8; 4];
        for (i, a) in asc.iter_mut().enumerate().skip(32) {
            *a = m.width((i as u8 as char).encode_utf8(&mut b), FONT);
        }
        Tm { asc, m }
    }

    fn w(&self, s: &str) -> f32 {
        let mut t = 0.0;
        for c in s.chars() {
            if (c as u32) < 128 {
                t += self.asc[c as usize];
            } else {
                let mut b = [0u8; 4];
                t += self.m.width(c.encode_utf8(&mut b), FONT);
            }
        }
        t
    }

    /// the widest line of `s`
    fn wide(&self, s: &str) -> f32 {
        s.split('\n').map(|l| self.w(l)).fold(0.0, f32::max)
    }
}

/// the brackets a generic's `~ … ~` becomes: Mermaid's `parseGenericTypes`
fn generic(input: &str) -> Cow<'_, str> {
    if !input.contains('~') {
        return Cow::Borrowed(input);
    }
    let tildes = |s: &str| s.bytes().filter(|&b| b == b'~').count();
    let process = |s: &str| -> String {
        let count = tildes(s);
        if count <= 1 {
            return s.to_string();
        }
        let (lead, text) = if count % 2 != 0 && s.starts_with('~') { (true, &s[1..]) } else { (false, s) };
        let at: Vec<usize> = text.bytes().enumerate().filter(|&(_, b)| b == b'~').map(|(i, _)| i).collect();
        let mut kinds: Vec<(usize, &str)> = Vec::new();
        for k in 0..at.len() {
            if k + 1 + k < at.len() {
                kinds.push((at[k], "&lt;"));
                kinds.push((at[at.len() - 1 - k], "&gt;"));
            }
        }
        kinds.sort_by_key(|x| x.0);
        let mut out = String::with_capacity(text.len() + 8);
        if lead {
            out.push('~');
        }
        let mut done = 0;
        for (i, rep) in kinds {
            out.push_str(&text[done..i]);
            out.push_str(rep);
            done = i + 1;
        }
        out.push_str(&text[done..]);
        out
    };
    // commas split the text into sets, joined again when the sets either side hold one `~` each
    let mut sets: Vec<&str> = Vec::new();
    let mut from = 0;
    while let Some(p) = input[from..].find(',') {
        sets.push(&input[from..from + p]);
        sets.push(",");
        from += p + 1;
    }
    sets.push(&input[from..]);
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sets.len() {
        let prev = if i > 0 { sets[i - 1] } else { "" };
        let next = sets.get(i + 1).copied().unwrap_or("");
        let joins = sets[i] == "," && i > 0 && i + 1 < sets.len();
        if joins && tildes(prev) == 1 && tildes(next) == 1 {
            out.pop();
            out.push(process(&format!("{prev},{next}")));
            i += 1;
        } else {
            out.push(process(sets[i]));
        }
        i += 1;
    }
    Cow::Owned(out.concat())
}

/// a label as drawn: entities decoded, `<br>` a line break
fn plain(s: &str) -> Cow<'_, str> {
    if s.contains(['<', '&', '\\']) {
        // a written `\n` is a line break too
        Cow::Owned(plain_label(&s.replace("\\n", "\n"), LabelType::Text))
    } else {
        Cow::Borrowed(s)
    }
}

/// the text of a member row
fn member_text(m: &Member) -> String {
    let mut t = String::with_capacity(m.name.len() + m.parameters.len() + m.return_type.len() + 8);
    t.push_str(&m.visibility);
    t.push_str(&generic(&m.name));
    if m.kind == "method" {
        t.push('(');
        t.push_str(&generic(&m.parameters));
        t.push(')');
        if !m.return_type.is_empty() {
            t.push_str(" : ");
            t.push_str(&generic(&m.return_type));
        }
    }
    let t2 = plain(t.trim());
    t2.into_owned()
}

fn class_title(c: &Class) -> String {
    let label = if c.markdown && c.label.len() >= 2 { &c.label[1..c.label.len() - 1] } else { &c.label };
    let mut t = plain(label).into_owned();
    if !c.r#type.is_empty() {
        t.push('<');
        t.push_str(&plain(&generic(&c.r#type)));
        t.push('>');
    }
    t
}

/// `v` with one decimal, without going through the formatting machinery
#[inline]
fn n1(o: &mut String, v: f32) {
    let t = (v * 10.0).round() as i64;
    if t < 0 {
        o.push('-');
    }
    let a = t.unsigned_abs();
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut int = a / 10;
    i -= 1;
    buf[i] = b'0' + (a % 10) as u8;
    i -= 1;
    buf[i] = b'.';
    loop {
        i -= 1;
        buf[i] = b'0' + (int % 10) as u8;
        int /= 10;
        if int == 0 {
            break;
        }
    }
    o.push_str(std::str::from_utf8(&buf[i..]).unwrap_or("0.0"));
}

fn esc(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut done = 0;
    for (i, &c) in b.iter().enumerate() {
        let rep = match c {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            0..=8 | 11..=31 => "",
            _ => continue,
        };
        out.push_str(&s[done..i]);
        out.push_str(rep);
        done = i + 1;
    }
    out.push_str(&s[done..]);
}

struct Row {
    text: String,
    classifier: u8,
}

struct BoxView {
    w: f32,
    h: f32,
    annotation: Option<String>,
    title: String,
    attrs: Vec<Row>,
    methods: Vec<Row>,
    /// y of the two dividers
    div: [f32; 2],
    fill: Option<String>,
    stroke: Option<String>,
    stroke_w: Option<String>,
    color: Option<String>,
    dash: Option<String>,
}

enum Kind {
    Class(BoxView),
    Interface(String),
    Note(String),
}

struct NodeView {
    kind: Kind,
    id: String,
}

/// the styles of a class: what its style classes say, then its own
fn class_style(c: &Class, doc: &Document, skipped: &mut usize) -> Style {
    let mut s = Style::default();
    let mut lines: Vec<String> = Vec::new();
    for cls in &c.classes {
        if cls == "default" || cls == "clickable" {
            continue;
        }
        if let Some(sc) = doc.style_classes.iter().find(|x| &x.id == cls) {
            for l in &sc.styles {
                split_styles(l, &mut lines);
            }
        }
    }
    lines.extend(c.styles.iter().cloned());
    *skipped += s.apply(&lines);
    s
}

/// `fill:#f9f,stroke:#333` as separate declarations (commas inside parentheses stay)
fn split_styles(s: &str, out: &mut Vec<String>) {
    let mut depth = 0;
    let mut from = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth <= 0 => {
                out.push(s[from..i].to_string());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[from..].to_string());
}

fn measure_class(c: &Class, doc: &Document, tm: &Tm, skipped: &mut usize) -> BoxView {
    let title = class_title(c);
    let annotation = c.annotations.first().map(|a| format!("«{a}»"));
    let mut y = PAD;
    let mut widest = tm.wide(&title) * BOLD + BOLD_PLUS;
    if let Some(a) = &annotation {
        widest = widest.max(tm.wide(a));
        y += LH;
    }
    y += LH + PAD;
    let none = c.attributes.is_empty() && c.methods.is_empty();
    let mut div = [0.0; 2];
    let mut lists: [Vec<Row>; 2] = [Vec::new(), Vec::new()];
    for (k, list) in [&c.attributes, &c.methods].into_iter().enumerate() {
        div[k] = y;
        if list.is_empty() {
            y += if none { 1.5 * PAD } else { 2.0 * PAD };
            continue;
        }
        let mut at = PAD;
        for (j, m) in list.iter().enumerate() {
            let text = member_text(m);
            widest = widest.max(tm.wide(&text));
            at += LH * text.split('\n').count() as f32;
            if j > 0 {
                at += ROW_GAP;
            }
            lists[k].push(Row { text, classifier: m.classifier.as_bytes().first().copied().unwrap_or(0) });
        }
        y += at + PAD;
    }
    let st = class_style(c, doc, skipped);
    let [attrs, methods] = lists;
    BoxView { w: widest + 2.0 * PAD, h: y, annotation, title, attrs, methods, div, fill: st.fill, stroke: st.stroke, stroke_w: st.stroke_width, color: st.color, dash: st.dash }
}

fn direction(d: &str) -> layered::Direction {
    match d {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    }
}

/// a diagram parsed, measured and laid out: what the SVG and the other formats are both drawn from
struct Laid {
    doc: Document,
    palette: Palette,
    views: Vec<NodeView>,
    nodes: Vec<layered::Node>,
    edges: Vec<layered::Edge>,
    rel_labels: Vec<String>,
    note_edges: Vec<(usize, usize)>,
    cluster_titles: Vec<String>,
    lay: layered::Layout,
    skipped: usize,
    /// ids in the layout that name no node
    unknown: Vec<String>,
    t1: std::time::Duration,
    t2: std::time::Duration,
}

fn lay_out(src: &str, theme: &str, fast: bool, tm: &Tm, t0: crate::clock::Instant, pins: Option<&crate::pins::Pins>) -> Result<Laid, String> {
    let palette = Palette::resolve(Some(theme), Some(src), "paper")?;
    let doc = parse_with(src, &Limits::NONE)?;
    let mut skipped = 0usize;

    // nodes: classes, then lollipop interfaces, then notes
    let mut class_ix: HashMap<&str, usize> = HashMap::with_capacity(doc.classes.len());
    let mut views: Vec<NodeView> = Vec::with_capacity(doc.classes.len() + doc.interfaces.len() + doc.notes.len());
    let mut nodes: Vec<layered::Node> = Vec::with_capacity(views.capacity());
    for c in &doc.classes {
        class_ix.insert(c.id.as_str(), views.len());
        let b = measure_class(c, &doc, &tm, &mut skipped);
        nodes.push(layered::Node { w: b.w, h: b.h });
        views.push(NodeView { kind: Kind::Class(b), id: c.id.clone() });
    }
    let mut iface_ix: HashMap<&str, usize> = HashMap::new();
    for i in &doc.interfaces {
        iface_ix.insert(i.id.as_str(), views.len());
        let label = plain(&i.label).into_owned();
        nodes.push(layered::Node { w: tm.wide(&label) + 16.0, h: LH + 8.0 });
        views.push(NodeView { kind: Kind::Interface(label), id: i.id.clone() });
    }
    let mut note_ix: HashMap<&str, usize> = HashMap::new();
    for n in &doc.notes {
        note_ix.insert(n.id.as_str(), views.len());
        let text = plain(if n.markdown && n.text.len() >= 2 { &n.text[1..n.text.len() - 1] } else { &n.text }).into_owned();
        nodes.push(layered::Node { w: tm.wide(&text) + 2.0 * PAD, h: LH * text.split('\n').count() as f32 + 12.0 });
        views.push(NodeView { kind: Kind::Note(text), id: n.id.clone() });
    }
    let node_of = |id: &str| class_ix.get(id).or_else(|| iface_ix.get(id)).copied();

    // edges: relationships, then the dotted line of each note that names a class
    let mut edges: Vec<layered::Edge> = Vec::with_capacity(doc.relations.len() + doc.notes.len());
    let mut rel_labels: Vec<String> = Vec::with_capacity(doc.relations.len());
    for r in &doc.relations {
        let label = r.label.as_deref().map(|l| plain(l).into_owned()).unwrap_or_default();
        let (a, b) = (node_of(&r.start.id).unwrap_or(0), node_of(&r.end.id).unwrap_or(0));
        edges.push(layered::Edge { from: a, to: b, label: (!label.is_empty()).then(|| (tm.wide(&label) + 24.0, LH + 8.0)), min_len: 1 });
        rel_labels.push(label);
    }
    let mut note_edges: Vec<(usize, usize)> = Vec::new();
    for n in &doc.notes {
        if let Some(c) = &n.class {
            if let Some(&ci) = class_ix.get(split_class_name(c).0) {
                note_edges.push((edges.len(), note_ix[n.id.as_str()]));
                edges.push(layered::Edge { from: note_ix[n.id.as_str()], to: ci, label: None, min_len: 1 });
            }
        }
    }

    // namespaces, outermost first
    let ns_pos: HashMap<&str, usize> = doc.namespaces.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let depth = |mut i: usize| {
        let mut d = 0;
        while let Some(&p) = doc.namespaces[i].parent.as_deref().and_then(|p| ns_pos.get(p)) {
            i = p;
            d += 1;
            if d > doc.namespaces.len() {
                break;
            }
        }
        d
    };
    let mut order: Vec<usize> = (0..doc.namespaces.len()).collect();
    order.sort_by_key(|&i| depth(i));
    let mut new_of = vec![0usize; order.len()];
    for (new, &old) in order.iter().enumerate() {
        new_of[old] = new;
    }
    let mut clusters: Vec<layered::Cluster> = Vec::with_capacity(order.len());
    let mut cluster_titles: Vec<String> = Vec::with_capacity(order.len());
    for &old in &order {
        let ns = &doc.namespaces[old];
        let title = plain(if ns.markdown && ns.label.len() >= 2 { &ns.label[1..ns.label.len() - 1] } else { &ns.label }).into_owned();
        let mut members: Vec<usize> = ns.classes.iter().filter_map(|c| class_ix.get(c.as_str()).copied()).collect();
        members.extend(ns.notes.iter().filter_map(|n| note_ix.get(n.as_str()).copied()));
        let children = ns.children.iter().filter_map(|c| ns_pos.get(c.as_str())).map(|&c| new_of[c]).collect();
        clusters.push(layered::Cluster { nodes: members, children, pad: 16.0, title: (tm.w(&title) + 8.0, 20.0) });
        cluster_titles.push(title);
    }

    let t1 = t0.elapsed();
    let (pinned, unknown) = pins.map_or((vec![], vec![]), |p| crate::pins::resolve(p, &views.iter().map(|v| Some(v.id.as_str())).collect::<Vec<_>>()));
    let ends: Vec<(String, String)> = edges.iter().map(|e| (views[e.from].id.clone(), views[e.to].id.clone())).collect();
    let keys: Vec<Option<String>> = crate::pins::edge_keys(&ends).into_iter().enumerate().map(|(k, key)| (k < doc.relations.len()).then_some(key)).collect();
    let vias = pins.map_or(vec![], |p| crate::pins::resolve_vias(&p.vias, &keys).0);
    let mut params = layered::Params { direction: direction(doc.direction), fast, pins: pinned, vias, ..Default::default() };
    if !params.pins.is_empty() {
        // the lines that a pin leaves alone stay as they are drawn without it
        let natural = layered::layout(&nodes, &edges, &clusters, &layered::Params { pins: vec![], vias: vec![], ..params.clone() });
        let vertical = matches!(doc.direction, "TB" | "BT");
        params.drawn = Some(layered::Drawn { routes: (0..edges.len()).map(|k| final_route(&natural, &nodes, &edges, k, vertical).unwrap_or_default()).collect(), labels: natural.labels.clone() });
    }
    let lay = layered::layout(&nodes, &edges, &clusters, &params);
    let t2 = t0.elapsed();
    Ok(Laid { doc, palette, views, nodes, edges, rel_labels, note_edges, cluster_titles, lay, skipped, unknown, t1, t2 })
}

fn layout_json(l: &Laid, pins: Option<&crate::pins::Pins>) -> String {
    let nodes: Vec<_> = l.views.iter().enumerate().map(|(i, v)| (v.id.clone(), l.lay.pos[i], (l.nodes[i].w, l.nodes[i].h))).collect();
    let n = l.doc.relations.len();
    let ends: Vec<(String, String)> = l.edges.iter().take(n).map(|e| (l.views[e.from].id.clone(), l.views[e.to].id.clone())).collect();
    let vertical = matches!(l.doc.direction, "TB" | "BT");
    let routes: Vec<Vec<(f32, f32)>> = (0..n).map(|k| final_route(&l.lay, &l.nodes, &l.edges, k, vertical).unwrap_or_default()).collect();
    let lines = crate::pins::edges_out(&ends, &routes, &l.lay.via_used, pins.map(|p| &p.vias), true);
    crate::pins::layout_json_with(&nodes, &lines)
}

/// what the drawing leaves out
fn left_out(l: &Laid) -> Vec<String> {
    let doc = &l.doc;
    let mut notes = Vec::new();
    if l.skipped > 0 {
        notes.push(format!("{} style properties are not drawn (only fill, stroke, stroke-width, stroke-dasharray and color are)", l.skipped));
    }
    let extra = doc.classes.iter().filter(|c| c.annotations.len() > 1).count();
    if extra > 0 {
        notes.push(format!("{extra} classes have more than one annotation; only the first is drawn"));
    }
    let links = doc.classes.iter().filter(|c| c.link.is_some() || c.have_callback || c.tooltip.is_some()).count();
    if links > 0 {
        notes.push(format!("{links} classes have links, callbacks or tooltips; they are not drawn"));
    }
    if doc.title.is_some() {
        notes.push("the front matter title is not drawn".into());
    }
    notes.extend(crate::pins::unknown_note(&l.unknown));
    notes
}

/// parse, build, lay out and draw a class diagram. `theme` is a preset name or a theme file (see
/// [`crate::look`]), with the diagram's own `themeVariables` on top; `fast` trades layout quality for speed on big diagrams.
pub fn render(src: &str, theme: &str, fast: bool) -> Result<Rendered, String> {
    render_with(src, theme, fast, None)
}

/// [`render`] with nodes pinned to the positions in `pins` (the rest laid out as usual, edges
/// routed around the pinned boxes). With `Some`, the SVG carries its layout in a `<metadata>`
/// block and `layout` has the same JSON.
pub fn render_with(src: &str, theme: &str, fast: bool, pins: Option<&crate::pins::Pins>) -> Result<Rendered, String> {
    let t0 = crate::clock::Instant::now();
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let l = lay_out(src, theme, fast, &tm, t0, pins)?;
    let mut svg = write_svg(&l.doc, &l.views, &l.nodes, &l.edges, &l.rel_labels, &l.note_edges, &l.lay, &l.cluster_titles, &l.palette, &tm);
    let layout = pins.map(|_| layout_json(&l, pins));
    if let Some(j) = &layout {
        svg = crate::pins::embed(&svg, j);
    }
    let t3 = t0.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Rendered { svg, notes: left_out(&l), phases: (ms(l.t1), ms(l.t2 - l.t1), ms(t3 - l.t2)), layout })
}

/// What is wrong with the drawing of `src` laid out with `pins`: boxes on top of each other,
/// lines through boxes, lines that meet a box at one point or run alongside each other, crossings,
/// bends and detours, counted on the lines as drawn (see [`crate::flow::Check`]).
pub fn check(src: &str, fast: bool, pins: Option<&crate::pins::Pins>) -> Result<crate::flow::Check, String> {
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let l = lay_out(src, "paper", fast, &tm, crate::clock::Instant::now(), pins)?;
    let vertical = matches!(l.doc.direction, "TB" | "BT");
    let names: Vec<String> = l.views.iter().map(|v| v.id.clone()).collect();
    let rects: Vec<crate::pinned::Rect> = l.nodes.iter().enumerate().map(|(i, n)| crate::pinned::Rect { x0: l.lay.pos[i].0, y0: l.lay.pos[i].1, x1: l.lay.pos[i].0 + n.w, y1: l.lay.pos[i].1 + n.h }).collect();
    let ends: Vec<(usize, usize)> = l.edges.iter().map(|e| (e.from, e.to)).collect();
    let routes: Vec<Vec<(f32, f32)>> = (0..l.edges.len()).map(|k| final_route(&l.lay, &l.nodes, &l.edges, k, vertical).unwrap_or_default()).collect();
    Ok(crate::flow::measure(&names, &rects, &ends, &routes, crate::flow::EdgeStyle::Orthogonal))
}

/// The same drawing as a [`Scene`] for the other file formats: the same layout, the same routes
/// and label places as [`render`]'s SVG.
pub fn scene(src: &str, theme: &str, fast: bool) -> Result<(Scene, Vec<String>), String> {
    scene_with(src, theme, fast, None)
}

/// [`scene`] with nodes pinned (see [`render_with`])
pub fn scene_with(src: &str, theme: &str, fast: bool, pins: Option<&crate::pins::Pins>) -> Result<(Scene, Vec<String>), String> {
    let t0 = crate::clock::Instant::now();
    let metrics = Metrics::new(include_bytes!("../../assets/Arimo.ttf"));
    let tm = Tm::new(&metrics);
    let l = lay_out(src, theme, fast, &tm, t0, pins)?;
    let sc = to_scene(&l, &tm);
    Ok((sc, left_out(&l)))
}


fn smooth(o: &mut String, pts: &[(f32, f32)], r: f32) {
    let _ = write!(o, "M{:.1},{:.1}", pts[0].0, pts[0].1);
    for i in 1..pts.len() {
        if i + 1 == pts.len() {
            let _ = write!(o, "L{:.1},{:.1}", pts[i].0, pts[i].1);
            break;
        }
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (l1, l2) = ((b.0 - a.0).hypot(b.1 - a.1), (c.0 - b.0).hypot(c.1 - b.1));
        let k = r.min(l1 / 2.0).min(l2 / 2.0);
        if l1 < 0.01 || l2 < 0.01 || k < 0.5 {
            let _ = write!(o, "L{:.1},{:.1}", b.0, b.1);
            continue;
        }
        let (p, q) = ((b.0 - (b.0 - a.0) / l1 * k, b.1 - (b.1 - a.1) / l1 * k), (b.0 + (c.0 - b.0) / l2 * k, b.1 + (c.1 - b.1) / l2 * k));
        let _ = write!(o, "L{:.1},{:.1}Q{:.1},{:.1} {:.1},{:.1}", p.0, p.1, b.0, b.1, q.0, q.1);
    }
}

fn unit(a: (f32, f32), b: (f32, f32)) -> Option<(f32, f32)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dy);
    (l > 1e-3).then(|| (dx / l, dy / l))
}

/// Draws the end marker of a relationship whose line meets the box at `tip`, `d` pointing back
/// along the line. Returns how far the line is cut short.
fn marker(o: &mut String, ty: &str, tip: (f32, f32), d: (f32, f32), line: &str, fill: &str) -> f32 {
    let n = (-d.1, d.0);
    let at = |k: f32, w: f32| (tip.0 + d.0 * k + n.0 * w, tip.1 + d.1 * k + n.1 * w);
    match ty {
        "extension" => {
            let (a, b) = (at(7.0, 5.0), at(7.0, -5.0));
            let _ = write!(o, "<path d=\"M{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}Z\" fill=\"none\" stroke=\"{line}\" stroke-width=\"2\" stroke-linejoin=\"miter\"/>", tip.0, tip.1, a.0, a.1, b.0, b.1);
            7.0
        }
        "composition" | "aggregation" => {
            let (len, half) = if ty == "composition" { (17.0, 6.0) } else { (16.0, 5.0) };
            let (a, m, b) = (at(len / 2.0, half), at(len, 0.0), at(len / 2.0, -half));
            let paint = if ty == "composition" { format!("fill=\"{line}\" stroke=\"none\"") } else { format!("fill=\"none\" stroke=\"{line}\" stroke-width=\"2\"") };
            let _ = write!(o, "<path d=\"M{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}Z\" {paint} stroke-linejoin=\"miter\"/>", tip.0, tip.1, a.0, a.1, m.0, m.1, b.0, b.1);
            len
        }
        "dependency" => {
            let (a, m, b) = (at(9.0, 6.0), at(4.0, 0.0), at(9.0, -6.0));
            let _ = write!(o, "<path d=\"M{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}L{:.1},{:.1}Z\" fill=\"{line}\" stroke=\"none\"/>", tip.0, tip.1, a.0, a.1, m.0, m.1, b.0, b.1);
            4.0
        }
        "lollipop" => {
            let c = at(6.0, 0.0);
            let _ = write!(o, "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"5\" fill=\"{fill}\" stroke=\"{line}\" stroke-width=\"2\"/>", c.0, c.1);
            11.0
        }
        _ => 0.0,
    }
}

/// Puts the two ends of a route on the faces of their boxes that face along the flow (the
/// bottom or top of a box in a top-down diagram), at the position of the neighbouring point.
fn fix_ends(r: &mut [(f32, f32)], a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), vertical: bool) {
    let n = r.len();
    if n < 2 {
        return;
    }
    let clamp = |v: f32, lo: f32, len: f32| v.clamp(lo + len.min(20.0) / 2.0, lo + len - len.min(20.0) / 2.0);
    if vertical {
        if r[1].1 > r[0].1 + 0.5 {
            r[0] = (clamp(r[1].0, a.0, a.2), a.1 + a.3);
        } else if r[1].1 < r[0].1 - 0.5 {
            r[0] = (clamp(r[1].0, a.0, a.2), a.1);
        }
        if r[n - 2].1 < r[n - 1].1 - 0.5 {
            r[n - 1] = (clamp(r[n - 2].0, b.0, b.2), b.1);
        } else if r[n - 2].1 > r[n - 1].1 + 0.5 {
            r[n - 1] = (clamp(r[n - 2].0, b.0, b.2), b.1 + b.3);
        }
    } else {
        if r[1].0 > r[0].0 + 0.5 {
            r[0] = (a.0 + a.2, clamp(r[1].1, a.1, a.3));
        } else if r[1].0 < r[0].0 - 0.5 {
            r[0] = (a.0, clamp(r[1].1, a.1, a.3));
        }
        if r[n - 2].0 < r[n - 1].0 - 0.5 {
            r[n - 1] = (b.0, clamp(r[n - 2].1, b.1, b.3));
        } else if r[n - 2].0 > r[n - 1].0 + 0.5 {
            r[n - 1] = (b.0 + b.2, clamp(r[n - 2].1, b.1, b.3));
        }
    }
}

/// A route with every slanted segment as two straight runs joined by a step half way between
/// the ranks, the way Mermaid draws relationships.
fn orthogonal(route: &[(f32, f32)], vertical: bool) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(route.len() * 2);
    out.push(route[0]);
    for w in route.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        if dx > 1.0 && dy > 1.0 {
            if vertical {
                let ym = (a.1 + b.1) / 2.0;
                out.push((a.0, ym));
                out.push((b.0, ym));
            } else {
                let xm = (a.0 + b.0) / 2.0;
                out.push((xm, a.1));
                out.push((xm, b.1));
            }
        }
        out.push(b);
    }
    out
}

/// The route of edge `k` as drawn: the layout's route with its ends on the faces of the boxes and
/// right-angled steps. A loop (one box at both ends) keeps the layout's ends.
fn final_route(lay: &layered::Layout, nodes: &[layered::Node], edges: &[layered::Edge], k: usize, vertical: bool) -> Option<Vec<(f32, f32)>> {
    let route = lay.routes.get(k).filter(|r| r.len() >= 2)?;
    if lay.fixed.get(k).copied().unwrap_or(false) {
        // re-routed after a drag: right-angled already, with its ends on the sides of the boxes
        return Some(route.clone());
    }
    let mut fixed = route.clone();
    let rect = |i: usize| (lay.pos[i].0, lay.pos[i].1, nodes[i].w, nodes[i].h);
    if edges[k].from != edges[k].to {
        fix_ends(&mut fixed, rect(edges[k].from), rect(edges[k].to), vertical);
    }
    Some(orthogonal(&fixed, vertical))
}

#[allow(clippy::too_many_arguments)]
fn write_svg(doc: &Document, views: &[NodeView], nodes: &[layered::Node], edges: &[layered::Edge], rel_labels: &[String], note_edges: &[(usize, usize)], lay: &layered::Layout, cluster_titles: &[String], p: &Palette, tm: &Tm) -> String {
    let (w, h) = (lay.size.0 + 20.0, lay.size.1 + 20.0);
    let rows: usize = views.iter().map(|v| if let Kind::Class(b) = &v.kind { b.attrs.len() + b.methods.len() } else { 0 }).sum();
    let mut o = String::with_capacity(2048 + views.len() * 700 + rows * 130 + edges.len() * 500);
    let _ = write!(o, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-10 -10 {w:.0} {h:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" font-family=\"{}\" font-size=\"{FONT}\">", p.font);
    if !doc.acc_title.is_empty() {
        o.push_str("<title>");
        esc(&doc.acc_title, &mut o);
        o.push_str("</title>");
    }
    if !doc.acc_descr.is_empty() {
        o.push_str("<desc>");
        esc(&doc.acc_descr, &mut o);
        o.push_str("</desc>");
    }
    let _ = write!(o, "<rect x=\"-10\" y=\"-10\" width=\"{w:.0}\" height=\"{h:.0}\" fill=\"{}\"/>", p.bg);

    // namespaces, outermost first
    for (i, title) in cluster_titles.iter().enumerate() {
        let Some(&(x, y, cw, ch)) = lay.clusters.get(i) else { continue };
        let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{cw:.1}\" height=\"{ch:.1}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>", p.cluster_fill, p.cluster_stroke);
        if !title.is_empty() {
            let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{}\">", x + cw / 2.0, y + 20.67, p.text);
            esc(title, &mut o);
            o.push_str("</text>");
        }
    }

    // relationships and note lines
    let vertical = matches!(doc.direction, "TB" | "BT");
    let mut ends: Vec<Option<Vec<(f32, f32)>>> = Vec::with_capacity(edges.len());
    for (k, r) in doc.relations.iter().enumerate() {
        let Some(route) = final_route(lay, nodes, edges, k, vertical) else {
            ends.push(None);
            continue;
        };
        let route = &route;
        let mut pts = route.clone();
        let n = pts.len();
        let mut markers = String::new();
        if let Some(d) = unit(pts[0], pts[1]) {
            let cut = marker(&mut markers, r.start.r#type, pts[0], d, &p.line, &p.node_fill);
            if cut > 0.0 && (pts[1].0 - pts[0].0).hypot(pts[1].1 - pts[0].1) > cut {
                pts[0] = (pts[0].0 + d.0 * cut, pts[0].1 + d.1 * cut);
            }
        }
        if let Some(d) = unit(route[n - 1], route[n - 2]) {
            let cut = marker(&mut markers, r.end.r#type, route[n - 1], d, &p.line, &p.node_fill);
            if cut > 0.0 && (route[n - 1].0 - route[n - 2].0).hypot(route[n - 1].1 - route[n - 2].1) > cut {
                pts[n - 1] = (route[n - 1].0 + d.0 * cut, route[n - 1].1 + d.1 * cut);
            }
        }
        o.push_str("<path d=\"");
        smooth(&mut o, &pts, 5.0);
        let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{LINE_W}\"", p.line);
        if r.line == "dotted" {
            o.push_str(" stroke-dasharray=\"3\"");
        }
        o.push_str("/>");
        o.push_str(&markers);
        ends.push(Some(route.clone()));
    }
    for &(k, _) in note_edges {
        let Some(route) = final_route(lay, nodes, edges, k, vertical) else { continue };
        o.push_str("<path d=\"");
        smooth(&mut o, &route, 5.0);
        let _ = write!(o, "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{LINE_W}\" stroke-dasharray=\"2\"/>", p.line);
    }

    // relationship labels and cardinalities
    for (k, r) in doc.relations.iter().enumerate() {
        if let (Some(Some((lx, ly))), false) = (lay.labels.get(k), rel_labels[k].is_empty()) {
            let (lw, lh) = edges[k].label.unwrap_or((0.0, 0.0));
            let _ = write!(o, "<rect x=\"{lx:.1}\" y=\"{ly:.1}\" width=\"{lw:.1}\" height=\"{lh:.1}\" rx=\"6\" fill=\"{}\" stroke=\"{}\"/><text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{}\">", p.label_bg, p.line, lx + lw / 2.0, ly + lh / 2.0 + 4.4, p.text);
            esc(&rel_labels[k], &mut o);
            o.push_str("</text>");
        }
        let Some(route) = &ends[k] else { continue };
        let n = route.len();
        for (text, at, back) in [(&r.start.multiplicity, route[0], route[1]), (&r.end.multiplicity, route[n - 1], route[n - 2])] {
            let Some(text) = text.as_deref().filter(|t| !t.is_empty()) else { continue };
            let Some(d) = unit(at, back) else { continue };
            let mut nrm = (-d.1, d.0);
            if nrm.1 < -0.01 || (nrm.1.abs() <= 0.01 && nrm.0 < 0.0) {
                nrm = (-nrm.0, -nrm.1);
            }
            let c =(at.0 + d.0 * 12.0 + nrm.0 * 13.0, at.1 + d.1 * 12.0 + nrm.1 * 13.0);
            let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"11\" fill=\"{}\">", c.0, c.1 + 4.0, p.text);
            esc(&plain(text), &mut o);
            o.push_str("</text>");
        }
    }

    // nodes
    let mut class_no = 0usize;
    for (i, v) in views.iter().enumerate() {
        let (x, y) = lay.pos[i];
        let (nw, nh) = (nodes[i].w, nodes[i].h);
        match &v.kind {
            Kind::Class(b) => {
                let tone = p.box_tone(&p.accents, &v.id, class_no, &p.row_text);
                class_no += 1;
                let (fill, stroke) = (b.fill.as_deref().unwrap_or(&tone.fill), b.stroke.as_deref().unwrap_or(&tone.stroke));
                let sw = b.stroke_w.as_deref().unwrap_or("2");
                let _ = write!(o, "<g class=\"node\" data-id=\"");
                esc(&v.id, &mut o);
                let _ = write!(o, "\"><rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{nw:.1}\" height=\"{nh:.1}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{sw}\"");
                if let Some(d) = &b.dash {
                    let _ = write!(o, " stroke-dasharray=\"{d}\"");
                }
                let _ = write!(o, "/><path d=\"M{x:.1},{:.1}h{nw:.1}M{x:.1},{:.1}h{nw:.1}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{sw}\"/>", y + b.div[0], y + b.div[1]);
                let color = b.color.as_deref().unwrap_or(&p.row_text);
                let cx = x + nw / 2.0;
                let mut ty = y + PAD;
                if let Some(a) = &b.annotation {
                    let _ = write!(o, "<text x=\"{cx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{color}\">", ty + BASE);
                    esc(a, &mut o);
                    o.push_str("</text>");
                    ty += LH;
                }
                let _ = write!(o, "<text x=\"{cx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-weight=\"700\" fill=\"{color}\">", ty + BASE);
                esc(&b.title, &mut o);
                o.push_str("</text>");
                for (k, rows) in [&b.attrs, &b.methods].into_iter().enumerate() {
                    let mut ry = y + b.div[k] + PAD;
                    for (j, r) in rows.iter().enumerate() {
                        if j > 0 {
                            ry += ROW_GAP;
                        }
                        o.push_str("<text x=\"");
                        n1(&mut o, x + PAD);
                        o.push_str("\" y=\"");
                        n1(&mut o, ry + BASE);
                        o.push_str("\" fill=\"");
                        o.push_str(color);
                        o.push('"');
                        match r.classifier {
                            b'*' => o.push_str(" font-style=\"italic\""),
                            b'$' => o.push_str(" text-decoration=\"underline\""),
                            _ => {}
                        }
                        o.push('>');
                        if r.text.contains('\n') {
                            for (li, line) in r.text.split('\n').enumerate() {
                                if li > 0 {
                                    ry += LH;
                                }
                                let _ = write!(o, "<tspan x=\"{:.1}\" y=\"{:.1}\">", x + PAD, ry + BASE);
                                esc(line, &mut o);
                                o.push_str("</tspan>");
                            }
                        } else {
                            esc(&r.text, &mut o);
                        }
                        o.push_str("</text>");
                        ry += LH;
                    }
                }
                o.push_str("</g>");
            }
            Kind::Interface(label) => {
                let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{}\">", x + nw / 2.0, y + nh / 2.0 + 4.6, p.text);
                esc(label, &mut o);
                o.push_str("</text>");
            }
            Kind::Note(text) => {
                let (nf, ns, nt) = (&p.note_fill, &p.note_stroke, &p.note_text);
                let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{nw:.1}\" height=\"{nh:.1}\" fill=\"{nf}\" stroke=\"{ns}\" stroke-width=\"2\"/>");
                for (j, line) in text.split('\n').enumerate() {
                    let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{nt}\">", x + nw / 2.0, y + 6.0 + LH * j as f32 + BASE);
                    esc(line, &mut o);
                    o.push_str("</text>");
                }
            }
        }
    }
    let _ = tm;
    o.push_str("</svg>");
    o
}


// the same drawing as shapes, for the other file formats

fn head_of(ty: &str) -> Head {
    match ty {
        "extension" => Head::Hollow,
        "composition" => Head::Diamond,
        "aggregation" => Head::DiamondOpen,
        "dependency" => Head::Filled,
        "lollipop" => Head::Circle,
        _ => Head::None,
    }
}

fn dash_of(d: &Option<String>) -> Dash {
    if d.is_some() { Dash::Dashed } else { Dash::Solid }
}

fn width_of(s: &Option<String>, default: f32) -> f32 {
    s.as_deref().and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(default)
}

/// A single line of text as an SVG viewer shows it: runs of white space (a line break too) are one space.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text block with its first baseline at `baseline`, as the SVG places it: `x` is the centre for
/// `Align::Center` and the left edge for `Align::Left`.
#[allow(clippy::too_many_arguments)]
fn put_text(sc: &mut Scene, role: &'static str, name: &str, group: Option<usize>, tm: &Tm, x: f32, baseline: f32, text: &str, size: f32, bold: bool, italic: bool, underline: bool, align: Align, color: &str) {
    if text.trim().is_empty() {
        return;
    }
    let k = size / FONT;
    let lines = text.split('\n').count() as f32;
    let w = tm.wide(text) * k * if bold { BOLD } else { 1.0 };
    let (lh, base) = (LH * k, BASE * k);
    let left = if align == Align::Center { x - w / 2.0 } else { x };
    sc.push(role, name, group, Sk::Text { x: left, y: baseline - base, w, h: lh * lines, text: text.to_string(), size, line_h: lh, bold, italic, underline, align, color: color.to_string() });
}

fn to_scene(l: &Laid, tm: &Tm) -> Scene {
    let (doc, p, views, nodes, edges, lay) = (&l.doc, &l.palette, &l.views, &l.nodes, &l.edges, &l.lay);
    let (w, h) = (lay.size.0 + 20.0, lay.size.1 + 20.0);
    let mut sc = Scene::new(-10.0, -10.0, w, h, &p.bg, "Class diagram");

    for (i, title) in l.cluster_titles.iter().enumerate() {
        let Some(&(x, y, cw, ch)) = lay.clusters.get(i) else { continue };
        let g = sc.group();
        sc.push("namespace", title, Some(g), Sk::Rect { x, y, w: cw, h: ch, radius: 0.0, fill: Some(p.cluster_fill.clone()), stroke: Some(p.cluster_stroke.clone()), sw: 1.0, dash: Dash::Solid });
        if !title.is_empty() {
            put_text(&mut sc, "namespace", title, Some(g), tm, x + cw / 2.0, y + 20.67, &one_line(title), FONT, false, false, false, Align::Center, &p.text);
        }
    }

    // nodes; `shape[i]` is the item a link to node `i` joins
    let mut shape: Vec<usize> = Vec::with_capacity(views.len());
    let mut class_no = 0usize;
    for (i, v) in views.iter().enumerate() {
        let (x, y) = lay.pos[i];
        let (nw, nh) = (nodes[i].w, nodes[i].h);
        match &v.kind {
            Kind::Class(b) => {
                let tone = p.box_tone(&p.accents, &v.id, class_no, &p.row_text);
                class_no += 1;
                let (fill, stroke) = (b.fill.clone().unwrap_or(tone.fill), b.stroke.clone().unwrap_or(tone.stroke));
                let sw = width_of(&b.stroke_w, 2.0);
                let g = sc.group();
                let gr = Some(g);
                let item = sc.push("class", &v.id, gr, Sk::Rect { x, y, w: nw, h: nh, radius: 0.0, fill: Some(fill), stroke: Some(stroke.clone()), sw, dash: dash_of(&b.dash) });
                shape.push(item);
                sc.pin(item, &v.id, (x, y));
                for d in b.div {
                    sc.push("divider", &v.id, gr, Sk::Rule { x1: x, y1: y + d, x2: x + nw, y2: y + d, stroke: stroke.clone(), sw, dash: Dash::Solid });
                }
                let color = b.color.as_deref().unwrap_or(&p.row_text);
                let cx = x + nw / 2.0;
                let mut ty = y + PAD;
                if let Some(a) = &b.annotation {
                    put_text(&mut sc, "annotation", &v.id, gr, tm, cx, ty + BASE, &one_line(a), FONT, false, false, false, Align::Center, color);
                    ty += LH;
                }
                put_text(&mut sc, "title", &v.id, gr, tm, cx, ty + BASE, &one_line(&b.title), FONT, true, false, false, Align::Center, color);
                for (k, rows) in [&b.attrs, &b.methods].into_iter().enumerate() {
                    let mut ry = y + b.div[k] + PAD;
                    for (j, r) in rows.iter().enumerate() {
                        if j > 0 {
                            ry += ROW_GAP;
                        }
                        put_text(&mut sc, if k == 0 { "attribute" } else { "method" }, &v.id, gr, tm, x + PAD, ry + BASE, &r.text, FONT, false, r.classifier == b'*', r.classifier == b'$', Align::Left, color);
                        ry += LH * r.text.split('\n').count() as f32;
                    }
                }
            }
            Kind::Interface(label) => {
                put_text(&mut sc, "interface", &v.id, None, tm, x + nw / 2.0, y + nh / 2.0 + 4.6, &one_line(label), FONT, false, false, false, Align::Center, &p.text);
                shape.push(sc.items.len() - 1);
                sc.pin(sc.items.len() - 1, &v.id, (x, y));
            }
            Kind::Note(text) => {
                let g = sc.group();
                let r = sc.push("note", &v.id, Some(g), Sk::Rect { x, y, w: nw, h: nh, radius: 0.0, fill: Some(p.note_fill.clone()), stroke: Some(p.note_stroke.clone()), sw: 2.0, dash: Dash::Solid });
                shape.push(r);
                sc.pin(r, &v.id, (x, y));
                put_text(&mut sc, "note", &v.id, Some(g), tm, x + nw / 2.0, y + 6.0 + BASE, text, FONT, false, false, false, Align::Center, &p.note_text);
            }
        }
    }

    // relationships, then the dotted lines of notes
    let vertical = matches!(doc.direction, "TB" | "BT");
    let mut routes: Vec<Option<Vec<(f32, f32)>>> = Vec::with_capacity(doc.relations.len());
    for (k, r) in doc.relations.iter().enumerate() {
        let route = final_route(lay, nodes, edges, k, vertical);
        if let Some(route) = &route {
            let name = format!("{} {}", r.start.id, r.end.id);
            sc.push("relation", &name, None, Sk::Link { pts: route.clone(), color: p.line.clone(), sw: LINE_W, dash: if r.line == "dotted" { Dash::Dotted } else { Dash::Solid }, start: head_of(r.start.r#type), end: head_of(r.end.r#type), from: Some(shape[edges[k].from]), to: Some(shape[edges[k].to]), rounded: true });
        }
        routes.push(route);
    }
    for &(k, _) in &l.note_edges {
        let Some(route) = final_route(lay, nodes, edges, k, vertical) else { continue };
        sc.push("note-link", "", None, Sk::Link { pts: route, color: p.line.clone(), sw: LINE_W, dash: Dash::Dotted, start: Head::None, end: Head::None, from: Some(shape[edges[k].from]), to: Some(shape[edges[k].to]), rounded: true });
    }

    // relationship labels and cardinalities
    for (k, r) in doc.relations.iter().enumerate() {
        if let (Some(Some((lx, ly))), false) = (lay.labels.get(k), l.rel_labels[k].is_empty()) {
            let (lw, lh) = edges[k].label.unwrap_or((0.0, 0.0));
            let g = sc.group();
            sc.push("label", &l.rel_labels[k], Some(g), Sk::Rect { x: *lx, y: *ly, w: lw, h: lh, radius: 6.0, fill: Some(p.label_bg.clone()), stroke: Some(p.line.clone()), sw: 1.0, dash: Dash::Solid });
            put_text(&mut sc, "label", &l.rel_labels[k], Some(g), tm, lx + lw / 2.0, ly + lh / 2.0 + 4.4, &one_line(&l.rel_labels[k]), FONT, false, false, false, Align::Center, &p.text);
        }
        let Some(route) = &routes[k] else { continue };
        let n = route.len();
        for (text, at, back) in [(&r.start.multiplicity, route[0], route[1]), (&r.end.multiplicity, route[n - 1], route[n - 2])] {
            let Some(text) = text.as_deref().filter(|t| !t.is_empty()) else { continue };
            let Some(d) = unit(at, back) else { continue };
            let mut nrm = (-d.1, d.0);
            if nrm.1 < -0.01 || (nrm.1.abs() <= 0.01 && nrm.0 < 0.0) {
                nrm = (-nrm.0, -nrm.1);
            }
            let c = (at.0 + d.0 * 12.0 + nrm.0 * 13.0, at.1 + d.1 * 12.0 + nrm.1 * 13.0);
            put_text(&mut sc, "cardinality", text, None, tm, c.0, c.1 + 4.0, &one_line(&plain(text)), 11.0, false, false, false, Align::Center, &p.text);
        }
    }
    sc.fit();
    sc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generics_become_brackets() {
        assert_eq!(generic("List~int~"), "List&lt;int&gt;");
        assert_eq!(generic("Map~K, V~"), "Map&lt;K, V&gt;");
        assert_eq!(generic("List~List~int~~"), "List&lt;List&lt;int&gt;&gt;");
        assert_eq!(generic("plain"), "plain");
    }

    #[test]
    fn draws_a_class_diagram() {
        let r = render("classDiagram\n  Animal <|-- Duck : is a\n  Animal : +int age\n  Animal : +isMammal() bool\n  class Duck {\n    <<abstract>>\n    +swim()*\n  }\n  note for Duck \"quacks\"\n  namespace N {\n    class Fish\n  }\n  Duck \"1\" o-- \"*\" Fish\n  Fish ()-- Pond\n", "default", false).unwrap();
        assert!(r.svg.starts_with("<svg") && r.svg.ends_with("</svg>"));
        assert_eq!(r.svg.matches("class=\"node\"").count(), 4);
        assert!(r.svg.contains("«abstract»"));
        assert!(r.svg.contains("+isMammal() : bool"));
    }

    #[test]
    fn every_theme_draws() {
        for t in ["default", "forest", "dark", "neutral"] {
            assert!(render("classDiagram\n  A --> B\n", t, true).is_ok());
        }
        assert!(render("classDiagram\n  A --> B\n", "nope", true).is_err());
    }
}
