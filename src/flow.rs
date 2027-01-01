//! Flowcharts end to end: Mermaid text -> model -> layered layout -> SVG.

use crate::flowchart::{self, Document, LabelType};
use crate::flowdraw::{self, Cluster, Edge, Flow, Head, Node, Palette, Shape, Stroke, Style};
use crate::layered;
use crate::lines::{Lines, Route};
use crate::text::Metrics;
use std::collections::HashMap;

/// the kind of diagram a text holds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Er,
    Flowchart,
    Class,
    State,
    /// one of the types in [`crate::diagrams`], by name
    Other(&'static str),
}

/// What the diagram is, from its header line (after front matter, blank lines, comments and
/// directives). Err names the header when it is not one we draw.
pub fn detect(src: &str) -> Result<Kind, String> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    // front matter: a `---` line, then lines to the next `---`
    let mut in_front = false;
    let mut first = None;
    for (n, l) in src.lines().map(str::trim).enumerate() {
        if l == "---" && (in_front || src.lines().take(n).all(|p| p.trim().is_empty() || p.trim().starts_with("%%"))) {
            in_front = !in_front;
            continue;
        }
        if in_front || l.is_empty() || l.starts_with("%%") {
            continue;
        }
        first = Some(l);
        break;
    }
    let Some(first) = first else { return Err("the diagram is empty".into()) };
    let word: String = first.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_ascii_lowercase();
    match word.as_str() {
        "erdiagram" => Ok(Kind::Er),
        "graph" | "flowchart" | "flowchart-elk" | "swimlane-beta" => Ok(Kind::Flowchart),
        "classdiagram" | "classdiagram-v2" => Ok(Kind::Class),
        // Mermaid's detector for state diagrams is case-sensitive
        "statediagram" | "statediagram-v2" if first.starts_with("stateDiagram") => Ok(Kind::State),
        other => match crate::diagrams::detect(first) {
            Some(name) => Ok(Kind::Other(name)),
            None => Err(format!("`{other}` diagrams are not supported yet (erDiagram, flowchart, classDiagram, stateDiagram and {} are)", crate::diagrams::names().join(", "))),
        },
    }
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(end) = rest.find(';').filter(|e| *e <= 8) {
            let name = &rest[1..end];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                "colon" => Some(':'),
                "semi" => Some(';'),
                "num" => Some('#'),
                "percnt" => Some('%'),
                "lpar" => Some('('),
                "rpar" => Some(')'),
                n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = ch {
                out.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

/// a label as plain lines: `<br>` is a line break, other tags and markdown marks go, entities decode
pub fn plain_label(text: &str, kind: LabelType) -> String {
    let mut out = String::with_capacity(text.len());
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            if let Some(end) = text[i..].find('>') {
                let tag = text[i + 1..i + end].trim().trim_end_matches('/').trim().to_ascii_lowercase();
                if tag == "br" {
                    out.push('\n');
                    i += end + 1;
                    continue;
                }
                // `<b>`, `</i>`, `<span ...>`: drop; a lone `<` followed by text stays
                if tag.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '/') {
                    i += end + 1;
                    continue;
                }
            }
        }
        let c = text[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    let out = decode_entities(&out);
    if kind == LabelType::Markdown {
        return out.replace("**", "").replace("__", "").replace(['*', '`'], "");
    }
    out
}

fn direction(d: &str) -> layered::Direction {
    match d {
        "LR" => layered::Direction::LR,
        "RL" => layered::Direction::RL,
        "BT" => layered::Direction::BT,
        _ => layered::Direction::TB,
    }
}

fn heads(ty: &str) -> (Head, Head) {
    let (double, base) = match ty.strip_prefix("double_") {
        Some(b) => (true, b),
        None => (false, ty),
    };
    let end = match base {
        "arrow_point" => Head::Arrow,
        "arrow_cross" => Head::Cross,
        "arrow_circle" => Head::Circle,
        _ => Head::None,
    };
    (if double { end } else { Head::None }, end)
}

/// a drawable flowchart and what the layout needs
pub struct Built {
    pub flow: Flow,
    pub direction: layered::Direction,
    pub clusters: Vec<layered::Cluster>,
    /// properties of `style` / `classDef` / `linkStyle` lines that are not drawn
    pub skipped: usize,
    pub default_curve: Option<String>,
    pub config_curve: Option<String>,
}

pub fn build(doc: &Document, m: &Metrics) -> Built {
    let mut skipped = 0;
    // a vertex named like a subgraph (from a link to it) is the subgraph, not a node
    let sg_ids: std::collections::HashSet<&str> = doc.subgraphs.iter().map(|s| s.id.as_str()).collect();
    let verts: Vec<&flowchart::Vertex> = doc.vertices.iter().filter(|v| !sg_ids.contains(v.id.as_str())).collect();
    // `style S fill:...` and `class S name` on a subgraph are recorded on that vertex
    let sg_vertex: HashMap<&str, &flowchart::Vertex> = doc.vertices.iter().filter(|v| sg_ids.contains(v.id.as_str())).map(|v| (v.id.as_str(), v)).collect();
    let index: HashMap<&str, usize> = verts.iter().enumerate().map(|(i, v)| (v.id.as_str(), i)).collect();
    let classes: HashMap<&str, &flowchart::Class> = doc.classes.iter().map(|c| (c.id.as_str(), c)).collect();
    let default_class = classes.get("default");

    let nodes: Vec<Node> = verts
        .iter()
        .map(|v| {
            let mut style = Style::default();
            if v.classes.is_empty() {
                if let Some(c) = default_class {
                    skipped += style.apply(&c.styles);
                }
            }
            for c in &v.classes {
                if let Some(c) = classes.get(c.as_str()) {
                    skipped += style.apply(&c.styles);
                }
            }
            skipped += style.apply(&v.styles);
            let shape = v.r#type.map_or(Shape::Rect, Shape::from_name);
            Node { id: v.id.clone(), label: plain_label(&v.text, v.label_type), shape, style }
        })
        .collect();

    // subgraphs: parents before children, so the drawing paints outer boxes first
    let sg_index: HashMap<&str, usize> = doc.subgraphs.iter().enumerate().map(|(i, s)| (s.id.as_str(), i)).collect();
    let n_sg = doc.subgraphs.len();
    let mut parent = vec![usize::MAX; n_sg];
    for (i, s) in doc.subgraphs.iter().enumerate() {
        for member in &s.nodes {
            if let Some(&c) = sg_index.get(member.as_str()) {
                parent[c] = i;
            }
        }
    }
    let depth = |mut i: usize| {
        let mut d = 0;
        while parent[i] != usize::MAX && d <= n_sg {
            i = parent[i];
            d += 1;
        }
        d
    };
    let mut order: Vec<usize> = (0..n_sg).collect();
    order.sort_by_key(|&i| depth(i));
    let mut new_of = vec![0usize; n_sg];
    for (new, &old) in order.iter().enumerate() {
        new_of[old] = new;
    }
    let mut clusters = Vec::with_capacity(n_sg);
    let mut drawn_clusters = Vec::with_capacity(n_sg);
    for &old in &order {
        let s = &doc.subgraphs[old];
        let title = plain_label(&s.title, s.label_type);
        let mut style = Style::default();
        let from_vertex = sg_vertex.get(s.id.as_str());
        for c in s.classes.iter().chain(from_vertex.iter().flat_map(|v| v.classes.iter())) {
            if let Some(c) = classes.get(c.as_str()) {
                skipped += style.apply(&c.styles);
            }
        }
        if let Some(v) = from_vertex {
            skipped += style.apply(&v.styles);
        }
        let tw = title.lines().map(|l| m.width(l, flowdraw::FONT)).fold(0.0, f32::max);
        let mut members = vec![];
        let mut children = vec![];
        for member in &s.nodes {
            if let Some(&c) = sg_index.get(member.as_str()) {
                children.push(new_of[c]);
            } else if let Some(&n) = index.get(member.as_str()) {
                members.push(n);
            }
        }
        clusters.push(layered::Cluster { nodes: members, children, pad: 16.0, title: (tw + 8.0, if title.is_empty() { 0.0 } else { 22.0 }) });
        drawn_clusters.push(Cluster { title, style });
    }
    // a subgraph's first node, for links that name a subgraph
    let first_node = |id: &str| -> Option<usize> {
        let mut cur = *sg_index.get(id)?;
        for _ in 0..=n_sg {
            let s = &doc.subgraphs[cur];
            if let Some(n) = s.nodes.iter().find_map(|m| index.get(m.as_str())) {
                return Some(*n);
            }
            cur = s.nodes.iter().find_map(|m| sg_index.get(m.as_str()).copied())?;
        }
        None
    };

    let mut edges = Vec::with_capacity(doc.edges.len());
    for e in &doc.edges {
        let (Some(a), Some(b)) = (index.get(e.start.as_str()).copied().or_else(|| first_node(&e.start)), index.get(e.end.as_str()).copied().or_else(|| first_node(&e.end))) else { continue };
        let cluster_of = |id: &str| if index.contains_key(id) { None } else { sg_index.get(id).map(|&c| new_of[c]) };
        let stroke = match e.stroke {
            "thick" => Stroke::Thick,
            "dotted" => Stroke::Dotted,
            "invisible" => Stroke::Invisible,
            _ => Stroke::Normal,
        };
        let (start, end) = heads(e.r#type);
        let mut style = Style::default();
        if let Some(lines) = &e.style {
            skipped += style.apply(lines);
        }
        edges.push(Edge { from: a, to: b, stroke, start, end, label: plain_label(&e.text, e.label_type), style, from_cluster: cluster_of(&e.start), to_cluster: cluster_of(&e.end), min_len: e.length.unwrap_or(1), curve: e.interpolate.clone() });
    }
    Built { flow: Flow { nodes, edges, clusters: drawn_clusters }, direction: direction(&doc.direction), clusters, skipped, default_curve: doc.default_interpolate.clone(), config_curve: doc.config_curve.clone() }
}

/// lay out and draw; the SVG text
pub fn draw(built: &Built, theme: &str, fast: bool, m: &Metrics) -> Result<String, String> {
    draw_timed(built, theme, fast, m).map(|(svg, _)| svg)
}

/// milliseconds spent measuring text, laying out, and writing the SVG
pub struct Phases {
    pub size: f64,
    pub layout: f64,
    pub svg: f64,
}

/// the text formats a flowchart can be written as
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Svg,
    Drawio,
    Excalidraw,
    Tldraw,
}

impl Format {
    /// from a file name's extension; None for `.png` (rasterised from the SVG) and unknown ones
    pub fn from_path(path: &str) -> Option<Format> {
        match path.rsplit('.').next()? {
            "svg" => Some(Format::Svg),
            "drawio" => Some(Format::Drawio),
            "excalidraw" => Some(Format::Excalidraw),
            "tldr" => Some(Format::Tldraw),
            _ => None,
        }
    }
}

pub fn draw_timed(built: &Built, theme: &str, fast: bool, m: &Metrics) -> Result<(String, Phases), String> {
    render(built, theme, fast, m, Format::Svg)
}

/// lay out and write the flowchart in `format`
pub fn render(built: &Built, theme: &str, fast: bool, m: &Metrics, format: Format) -> Result<(String, Phases), String> {
    render_with(built, &Palette::resolve(Some(theme), None, "paper")?, fast, m, format)
}

/// [`render`] with a resolved theme (see [`crate::look::Look::resolve`])
pub fn render_with(built: &Built, palette: &Palette, fast: bool, m: &Metrics, format: Format) -> Result<(String, Phases), String> {
    let r = render_pinned(built, palette, fast, m, format, None)?;
    Ok((r.out, r.phases))
}

/// a flowchart laid out and written
pub struct Flowed {
    pub out: String,
    pub phases: Phases,
    /// the node positions as eel layout JSON (see [`crate::pins`]); only when pins were given
    pub layout: Option<String>,
    /// node ids in the pins that the diagram does not have
    pub unknown: Vec<String>,
    pub unknown_curves: Vec<String>,
}

/// The layout of `built`: laid out as usual, with the nodes in `pins` (id -> top-left) fixed where
/// they are and the edges routed around them. With `Some`, an SVG carries its layout in a
/// `<metadata>` block, so it can be given back as the next `pins`.
pub fn layout_pinned(built: &Built, m: &Metrics, fast: bool, pins: Option<&crate::pins::Pins>) -> (Vec<flowdraw::Sized>, layered::Layout, Vec<String>) {
    layout_keeping(built, m, fast, pins, false, 0.0)
}

fn layout_keeping(built: &Built, m: &Metrics, fast: bool, pins: Option<&crate::pins::Pins>, keep_waypoints: bool, extra_gap: f32) -> (Vec<flowdraw::Sized>, layered::Layout, Vec<String>) {
    let sized = flowdraw::size_nodes(&built.flow, m);
    let nodes: Vec<layered::Node> = sized.iter().map(|s| layered::Node { w: s.w, h: s.h }).collect();
    let edges: Vec<layered::Edge> = built.flow.edges.iter().map(|e| layered::Edge { from: e.from, to: e.to, label: (!e.label.is_empty()).then(|| flowdraw::label_size(m, &e.label)), min_len: e.min_len }).collect();
    let ids: Vec<Option<&str>> = built.flow.nodes.iter().map(|n| Some(n.id.as_str())).collect();
    let (pinned, unknown) = pins.map_or((vec![], vec![]), |p| crate::pins::resolve(p, &ids));
    let keys: Vec<Option<String>> = crate::pins::edge_keys(&flow_ends(built)).into_iter().map(Some).collect();
    let vias = pins.map_or(vec![], |p| crate::pins::resolve_vias(&p.vias, &keys).0);
    let params = layered::Params { direction: built.direction, fast, pins: pinned, port_stubs: true, vias, keep_waypoints, ..Default::default() };
    let params = layered::Params { rank_gap: params.rank_gap + extra_gap, ..params };
    (sized, layered::layout(&nodes, &edges, &built.clusters, &params), unknown)
}

fn line_shapes(built: &Built, palette: &Palette) -> (Vec<Lines>, Vec<String>) {
    let mut unknown: Vec<String> = Vec::new();
    let mut shape = |name: &str| {
        let known = Lines::from_mermaid(name);
        if known.is_none() && !unknown.iter().any(|u| u == name) {
            unknown.push(name.to_string());
        }
        known
    };
    let fallback = palette.lines.or_else(|| palette.curve.as_deref().and_then(&mut shape)).unwrap_or_default();
    let shapes = built.flow.edges.iter().map(|e| e.curve.as_deref().or(built.default_curve.as_deref()).or(built.config_curve.as_deref()).and_then(&mut shape).unwrap_or(fallback)).collect();
    (shapes, unknown)
}

struct LaidOut {
    sized: Vec<flowdraw::Sized>,
    lay: layered::Layout,
    drawn: Vec<Option<Route>>,
    label_sizes: Vec<(f32, f32)>,
    unknown: Vec<String>,
    unknown_curves: Vec<String>,
}

impl LaidOut {
    fn new(built: &Built, m: &Metrics, fast: bool, pins: Option<&crate::pins::Pins>, palette: &Palette) -> LaidOut {
        const MOST_EXTRA_GAP: f32 = 110.0;
        let (shapes, unknown_curves) = line_shapes(built, palette);
        let shaped = shapes.iter().any(|&s| s != Lines::Straight);
        let (mut out, crowding) = LaidOut::at(built, m, fast, pins, &shapes, shaped, 0.0);
        if crowding > 4.0 {
            out = LaidOut::at(built, m, fast, pins, &shapes, shaped, crowding.min(MOST_EXTRA_GAP)).0;
        }
        out.unknown_curves = unknown_curves;
        out
    }

    fn at(built: &Built, m: &Metrics, fast: bool, pins: Option<&crate::pins::Pins>, shapes: &[Lines], shaped: bool, extra_gap: f32) -> (LaidOut, f32) {
        let (sized, lay, unknown) = layout_keeping(built, m, fast, pins, shaped, extra_gap);
        let mut out = LaidOut { sized, lay, drawn: Vec::new(), label_sizes: Vec::new(), unknown, unknown_curves: Vec::new() };
        let mut crowding = 0.0;
        if shaped {
            out.label_sizes = built.flow.edges.iter().map(|e| if e.label.is_empty() { (0.0, 0.0) } else { flowdraw::label_size(m, &e.label) }).collect();
            let sideways = matches!(built.direction, layered::Direction::LR | layered::Direction::RL);
            let routed = crate::lines::flow_routes(&built.flow, &out.sized, &out.placed(), shapes, sideways);
            out.drawn = routed.routes;
            for (k, at) in routed.moved_labels {
                out.lay.labels[k] = Some(at);
            }
            crowding = routed.crowding;
        }
        (out, crowding)
    }

    fn placed(&self) -> flowdraw::Placed<'_> {
        flowdraw::Placed { pos: &self.lay.pos, routes: &self.lay.routes, labels: &self.lay.labels, clusters: &self.lay.clusters, size: self.lay.size, drawn: &self.drawn, label_sizes: &self.label_sizes }
    }

    fn lines(&self, built: &Built) -> Vec<Vec<(f32, f32)>> {
        if self.drawn.is_empty() {
            return self.lay.routes.clone();
        }
        let placed = self.placed();
        (0..built.flow.edges.len()).map(|k| flowdraw::final_line(&built.flow, &self.sized, &placed, k).map_or_else(Vec::new, |l| l.points)).collect()
    }
}

/// the node ids at the two ends of each line
fn flow_ends(built: &Built) -> Vec<(String, String)> {
    built.flow.edges.iter().map(|e| (built.flow.nodes[e.from].id.clone(), built.flow.nodes[e.to].id.clone())).collect()
}

pub fn render_pinned(built: &Built, palette: &Palette, fast: bool, m: &Metrics, format: Format, pins: Option<&crate::pins::Pins>) -> Result<Flowed, String> {
    let t = crate::clock::Instant::now();
    let t1 = t.elapsed();
    let laid = LaidOut::new(built, m, fast, pins, palette);
    let t2 = t.elapsed();
    let (sized, lay, placed) = (&laid.sized, &laid.lay, laid.placed());
    let layout = pins.map(|_| {
        let list: Vec<_> = built.flow.nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), lay.pos[i], (sized[i].w, sized[i].h))).collect();
        let lines = crate::pins::edges_out(&flow_ends(built), &laid.lines(built), &lay.via_used, pins.map(|p| &p.vias), false);
        crate::pins::layout_json_with(&list, &lines)
    });
    let mut out = match format {
        Format::Svg => flowdraw::draw(&built.flow, sized, &placed, palette, m),
        Format::Drawio => crate::flow_export::drawio(&built.flow, sized, &placed, palette),
        Format::Excalidraw => crate::flow_export::excalidraw(&built.flow, sized, &placed, palette, m),
        Format::Tldraw => crate::flow_export::tldraw(&built.flow, sized, &placed, palette),
    };
    if let (Format::Svg, Some(j)) = (format, &layout) {
        out = crate::pins::embed(&out, j);
    }
    let t3 = t.elapsed();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    Ok(Flowed { out, phases: Phases { size: ms(t1), layout: ms(t2 - t1), svg: ms(t3 - t2) }, layout, unknown: laid.unknown, unknown_curves: laid.unknown_curves })
}

/// What is wrong with a laid-out flowchart: boxes on top of each other and lines through a box
/// that is not one of their ends. Node and edge names are the ones in the diagram.
#[derive(serde::Serialize, Debug, Default)]
pub struct Check {
    pub nodes: usize,
    pub edges: usize,
    /// pairs of nodes whose boxes overlap
    pub overlaps: Vec<(String, String)>,
    /// edges (`from->to`) drawn through the box of another node
    pub through_boxes: Vec<ThroughBox>,
    /// edge ends more than 1 px outside the box they belong to (an arrowhead floating off the box)
    pub loose_ends: usize,
    /// (edge, box) pairs where a straight run of at least 10 px lies along the side of a box, within
    /// 3 px of it (a line hugging a border)
    pub border_hugs: usize,
    /// pairs of edge ends that meet one box closer than `SHARED_PORT` (10 px) apart
    pub shared_ports: usize,
    /// pairs of edges with a stretch of at least 10 px that runs alongside the other's (within
    /// `PARALLEL` px, nearly parallel)
    pub parallel_overlaps: usize,
    /// pairs of edges that cross
    pub crossings: usize,
    /// corners over all edges
    pub bends: usize,
    /// how much longer the edges are than the shortest line in the diagram's own style (straight,
    /// or right-angled) between their ends, over all edges
    pub excess_length_pct: f32,
    /// the same for the worst edge
    pub worst_excess_pct: f32,
}

#[derive(serde::Serialize, Debug)]
pub struct ThroughBox {
    pub edge: String,
    pub node: String,
}

/// how a diagram draws its lines: straight between the ends, or right-angled
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeStyle {
    Straight,
    Orthogonal,
}

/// lay out `built` (with `pins`) and report what is wrong with it
pub fn check(built: &Built, m: &Metrics, fast: bool, pins: Option<&crate::pins::Pins>) -> Check {
    let names: Vec<String> = built.flow.nodes.iter().map(|n| n.id.clone()).collect();
    let (sized, lay, _) = layout_pinned(built, m, fast, pins);
    check_routes(built, names, &sized, &lay.pos, &lay.routes, EdgeStyle::Straight)
}

pub fn check_with(built: &Built, m: &Metrics, fast: bool, pins: Option<&crate::pins::Pins>, palette: &Palette) -> Check {
    let laid = LaidOut::new(built, m, fast, pins, palette);
    if laid.drawn.is_empty() {
        return check(built, m, fast, pins);
    }
    let names: Vec<String> = built.flow.nodes.iter().map(|n| n.id.clone()).collect();
    let placed = laid.placed();
    let routes: Vec<_> = (0..built.flow.edges.len()).map(|k| placed.drawn[k].as_ref().map_or_else(|| placed.routes[k].clone(), |r| r.points.clone())).collect();
    let right_angled = laid.drawn.iter().flatten().any(|r| r.lines == Lines::Orthogonal);
    check_routes(built, names, &laid.sized, &laid.lay.pos, &routes, if right_angled { EdgeStyle::Orthogonal } else { EdgeStyle::Straight })
}

fn check_routes(built: &Built, names: Vec<String>, sized: &[flowdraw::Sized], pos: &[(f32, f32)], routes: &[Vec<(f32, f32)>], style: EdgeStyle) -> Check {
    let rects: Vec<crate::pinned::Rect> = (0..names.len()).map(|i| crate::pinned::Rect { x0: pos[i].0, y0: pos[i].1, x1: pos[i].0 + sized[i].w, y1: pos[i].1 + sized[i].h }).collect();
    let ends: Vec<(usize, usize)> = built.flow.edges.iter().map(|e| (e.from, e.to)).collect();
    measure(&names, &rects, &ends, routes, style)
}

/// What is wrong with a drawing: `rects[i]` is the box of node `names[i]`, `ends[k]` the two nodes
/// of edge `k` and `routes[k]` its line as drawn (empty when it is not drawn). `style` is what the
/// excess length is measured against: the straight line between the ends, or the right-angled
/// way between them.
pub fn measure(names: &[String], rects: &[crate::pinned::Rect], ends: &[(usize, usize)], routes: &[Vec<(f32, f32)>], style: EdgeStyle) -> Check {
    let n = names.len();
    let rect = |i: usize| rects[i];
    let mut c = Check { nodes: n, edges: ends.len(), ..Default::default() };
    for i in 0..n {
        for j in (i + 1)..n {
            let (a, b) = (rect(i), rect(j));
            if a.x1.min(b.x1) - a.x0.max(b.x0) > 0.5 && a.y1.min(b.y1) - a.y0.max(b.y0) > 0.5 {
                c.overlaps.push((names[i].clone(), names[j].clone()));
            }
        }
    }
    for (k, &(from, to)) in ends.iter().enumerate() {
        let route = &routes[k];
        for v in 0..n {
            if v != from && v != to && route.windows(2).any(|w| crate::pinned::seg_hits(w[0], w[1], rect(v), 2.0)) {
                c.through_boxes.push(ThroughBox { edge: format!("{}->{}", names[from], names[to]), node: names[v].clone() });
            }
        }
    }
    for (k, &(from, to)) in ends.iter().enumerate() {
        let r = &routes[k];
        if r.len() < 2 {
            continue;
        }
        for (p, v) in [(r[0], from), (r[r.len() - 1], to)] {
            let b = rect(v);
            let off = (b.x0 - p.0).max(p.0 - b.x1).max(b.y0 - p.1).max(p.1 - b.y1);
            c.loose_ends += (off > 1.0 && from != to) as usize;
        }
        for v in 0..n {
            let b = rect(v);
            let hug = r.windows(2).any(|w| {
                let (vertical, horizontal) = ((w[0].0 - w[1].0).abs() < 0.5, (w[0].1 - w[1].1).abs() < 0.5);
                let shared = |a0: f32, a1: f32, b0: f32, b1: f32| a1.min(b1) - a0.max(b0) >= 10.0;
                (vertical && ((w[0].0 - b.x0).abs() < 3.0 || (w[0].0 - b.x1).abs() < 3.0) && shared(w[0].1.min(w[1].1), w[0].1.max(w[1].1), b.y0, b.y1))
                    || (horizontal && ((w[0].1 - b.y0).abs() < 3.0 || (w[0].1 - b.y1).abs() < 3.0) && shared(w[0].0.min(w[1].0), w[0].0.max(w[1].0), b.x0, b.x1))
            });
            c.border_hugs += (hug && b.x1 > b.x0 && b.y1 > b.y0) as usize;
        }
    }
    // ends meeting one box
    let mut at: Vec<Vec<(usize, (f32, f32))>> = vec![vec![]; n];
    for (k, r) in routes.iter().enumerate() {
        if r.len() >= 2 && ends[k].0 != ends[k].1 {
            at[ends[k].0].push((k, r[0]));
            at[ends[k].1].push((k, r[r.len() - 1]));
        }
    }
    for (v, list) in at.iter().enumerate() {
        // on a box too small to keep ends 10 px apart, ends on different sides are not one port
        let near = crate::pinned::SHARED_PORT.min(0.6 * (rects[v].x1 - rects[v].x0).min(rects[v].y1 - rects[v].y0));
        for i in 0..list.len() {
            for j in (i + 1)..list.len() {
                if (list[i].1 .0 - list[j].1 .0).hypot(list[i].1 .1 - list[j].1 .1) < near {
                    c.shared_ports += 1;
                }
            }
        }
    }
    let segs: Vec<Vec<((f32, f32), (f32, f32))>> = routes.iter().map(|r| r.windows(2).map(|w| (w[0], w[1])).collect()).collect();
    for i in 0..segs.len() {
        for j in (i + 1)..segs.len() {
            let (mut along, mut cross) = (false, false);
            for &(p, q) in &segs[i] {
                for &(s, t) in &segs[j] {
                    along |= crate::pinned::alongside(p, q, s, t) >= 10.0;
                    cross |= crate::pinned::crossing(p, q, s, t) || (style == EdgeStyle::Orthogonal && crate::pinned::touching(p, q, s, t));
                }
            }
            c.parallel_overlaps += along as usize;
            c.crossings += cross as usize;
        }
    }
    let (mut len, mut straight) = (0.0f32, 0.0f32);
    for (k, r) in routes.iter().enumerate() {
        if r.len() < 2 || ends[k].0 == ends[k].1 {
            continue;
        }
        let l: f32 = r.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let (dx, dy) = ((r[r.len() - 1].0 - r[0].0).abs(), (r[r.len() - 1].1 - r[0].1).abs());
        let d = if style == EdgeStyle::Straight { dx.hypot(dy) } else { dx + dy }.max(1.0);
        len += l;
        straight += d;
        c.worst_excess_pct = c.worst_excess_pct.max((l / d - 1.0) * 100.0);
        c.bends += r.len() - 2;
    }
    c.excess_length_pct = if straight > 0.0 { (len / straight - 1.0) * 100.0 } else { 0.0 };
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_diagram_kind() {
        assert_eq!(detect("erDiagram\n A ||--o{ B : x").unwrap(), Kind::Er);
        assert_eq!(detect("\n%% note\nflowchart TD\n A-->B").unwrap(), Kind::Flowchart);
        assert_eq!(detect("---\ntitle: t\n---\ngraph LR\n A-->B").unwrap(), Kind::Flowchart);
        assert!(detect("sequenceDiagram\n A->>B: hi").is_ok());
        assert!(detect("bogusDiagram\n x").unwrap_err().contains("bogusdiagram"));
        assert!(detect("  \n").is_err());
        assert_eq!(detect("classDiagram-v2\n A <|-- B").unwrap(), Kind::Class);
        assert_eq!(detect("stateDiagram-v2\n [*] --> A").unwrap(), Kind::State);
    }

    #[test]
    fn labels_become_plain_lines() {
        assert_eq!(plain_label("one<br/>two <b>bold</b> &amp; more", LabelType::Text), "one\ntwo bold & more");
        assert_eq!(plain_label("**bold** and *it*", LabelType::Markdown), "bold and it");
    }

    #[test]
    fn draws_a_flowchart_with_a_subgraph_and_a_link_to_it() {
        let m = Metrics::new(include_bytes!("../assets/Arimo.ttf"));
        let doc = flowchart::parse("flowchart TD\n A[Start] --> S\n subgraph S [Group]\n  B{ok?} -->|yes| C((end))\n  subgraph T\n   D\n  end\n end\n").unwrap();
        let built = build(&doc, &m);
        assert_eq!(built.flow.nodes.len(), 4);
        assert_eq!(built.clusters.len(), 2);
        // the outer subgraph is painted first
        assert_eq!(built.flow.clusters[0].title, "Group");
        let svg = draw(&built, "default", false, &m).unwrap();
        assert!(svg.starts_with("<svg") && svg.matches("class=\"node\"").count() == 4);
    }
}
